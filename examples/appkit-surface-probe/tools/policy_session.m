// Native-only diagnostic driver. Never changes another process's launch policy.
#import <AppKit/AppKit.h>
#import <spawn.h>
#import <sys/sysctl.h>
#import <sys/wait.h>
#import <unistd.h>

extern char **environ;

static void record(NSString *kind, NSDictionary *values) {
    NSMutableDictionary *row = [values mutableCopy];
    row[@"kind"] = kind;
    row[@"pid"] = @(getpid());
    NSData *data = [NSJSONSerialization dataWithJSONObject:row options:NSJSONWritingSortedKeys error:NULL];
    fprintf(stderr, "native_session %s\n", [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding].UTF8String);
}

static void turn(void) {
    // NSRunningApplication's dynamic properties need a main run-loop turn.
    [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.01]];
}

static NSRunningApplication *front(void) {
    return NSWorkspace.sharedWorkspace.frontmostApplication;
}

static BOOL session(void) {
#if defined(__arm64__)
    NSString *architecture = @"arm64";
#elif defined(__x86_64__)
    NSString *architecture = @"x86_64";
#else
#error Unsupported native diagnostic architecture
#endif
    int translated = 0;
    size_t size = sizeof(translated);
    int result = sysctlbyname("sysctl.proc_translated", &translated, &size, NULL, 0);
    NSRunningApplication *app = front();
    BOOL available = app && ![app.bundleIdentifier isEqualToString:@"com.apple.loginwindow"];
    record(@"session", @{@"front_pid": @(app.processIdentifier),
                         @"loginwindow": @([app.bundleIdentifier isEqualToString:@"com.apple.loginwindow"]),
                         @"foreground_available": @(available),
                         @"translated": @(translated), @"translated_sysctl": @(result),
                         @"compiled_architecture": architecture});
    return available;
}

static int idle(BOOL windowed) {
    NSApplication *app = NSApplication.sharedApplication;
    // Same standalone launch selection as Host::new, exactly once, before launch.
    if (![app setActivationPolicy:NSApplicationActivationPolicyRegular]) return 4;
    [app finishLaunching];
    NSWindow *window = nil;
    if (windowed) {
        window = [[NSWindow alloc] initWithContentRect:NSMakeRect(120, 120, 513, 317)
            styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                      NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable
            backing:NSBackingStoreBuffered defer:NO];
    }
    window.releasedWhenClosed = NO;
    [window makeKeyAndOrderFront:nil];
    [app activateIgnoringOtherApps:YES];
    NSInteger initial = app.activationPolicy, previous = initial;
    unsigned changes = 0;
    for (unsigned i = 0; i < 100; ++i) {
        @autoreleasepool {
            NSDate *end = [NSDate dateWithTimeIntervalSinceNow:.03];
            while (end.timeIntervalSinceNow > 0) {
                NSEvent *event = [app nextEventMatchingMask:NSEventMaskAny
                    untilDate:[NSDate dateWithTimeIntervalSinceNow:.002]
                    inMode:NSDefaultRunLoopMode dequeue:YES];
                if (event) [app sendEvent:event];
                [app updateWindows];
                NSInteger value = app.activationPolicy;
                if (value != previous) {
                    record(@"idle-transition", @{@"turn": @(i), @"from": @(previous), @"to": @(value),
                        @"app": [NSString stringWithFormat:@"%p", app],
                        @"window": [NSString stringWithFormat:@"%p", window],
                        @"content": [NSString stringWithFormat:@"%p", window.contentView],
                        @"active": @(app.active), @"key": @(window.keyWindow),
                        @"visible": @(window.visible), @"front_pid": @(front().processIdentifier)});
                    previous = value;
                    ++changes;
                }
            }
        }
    }
    [window orderOut:nil];
    [window close]; // ARC ends our strong window ownership after close.
    record(@"idle-result", @{@"initial": @(initial), @"changes": @(changes), @"windowed": @(windowed)});
    return changes ? 2 : 0;
}

static int child(char **arguments) {
    NSRunningApplication *original = front(); // strong across child lifetime
    pid_t pid;
    int error = posix_spawn(&pid, arguments[0], NULL, NULL, arguments, environ);
    if (error) {
        record(@"spawn-error", @{@"error": @(error)});
        return 4;
    }
    BOOL requested = NO, acquired = NO, lost = NO, policyMismatch = NO;
    NSInteger lastPolicy = -99;
    pid_t lastFront = -1;
    int status = 0;
    BOOL timedOut = YES;
    // Bound a wedged diagnostic; reap only the child this driver created.
    for (unsigned i = 0; i < 3000; ++i) {
        pid_t finished = waitpid(pid, &status, WNOHANG);
        if (finished == pid) { timedOut = NO; break; }
        if (finished < 0) return 4;
        @autoreleasepool {
            turn();
            NSRunningApplication *app = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
            if (!app || app.terminated) continue;
            NSInteger policy = app.activationPolicy;
            if (!requested && policy == NSApplicationActivationPolicyRegular) {
                requested = YES;
                BOOL accepted = [app activateWithOptions:0];
                record(@"activation-request", @{@"child_pid": @(pid), @"accepted": @(accepted)});
            }
            pid_t frontPid = front().processIdentifier;
            BOOL active = app.active && frontPid == pid;
            if (acquired && !active) lost = YES;
            if (acquired && policy != NSApplicationActivationPolicyRegular) policyMismatch = YES;
            acquired |= active && policy == NSApplicationActivationPolicyRegular;
            if (policy != lastPolicy || frontPid != lastFront) {
                record(@"child-state", @{@"child_pid": @(pid), @"policy": @(policy),
                    @"active": @(app.active), @"front_pid": @(frontPid),
                    @"executable_architecture": @(app.executableArchitecture)});
                lastPolicy = policy;
                lastFront = frontPid;
            }
        }
    }
    if (timedOut) { kill(pid, SIGTERM); waitpid(pid, &status, 0); }
    // Restore only if our child still owns foreground; do not fight a user's handoff.
    if (front().processIdentifier == pid) [original activateWithOptions:0];
    turn();
    BOOL restored = front().processIdentifier == original.processIdentifier;
    int code = timedOut ? 124 : WIFEXITED(status) ? WEXITSTATUS(status) : 128 + WTERMSIG(status);
    BOOL verified = acquired && !lost && restored && !policyMismatch;
    record(@"child-result", @{@"child_pid": @(pid), @"child_exit": @(code),
        @"foreground_acquired": @(acquired), @"foreground_lost": @(lost),
        @"restored": @(restored), @"policy_mismatch": @(policyMismatch), @"foreground_verified": @(verified)});
    // Preserve a real child failure even when session qualification also fails.
    return code ? code : policyMismatch ? 2 : verified ? 0 : 3;
}

int main(int argc, char **argv) {
    @autoreleasepool {
        BOOL available = session();
        if (argc == 2 && strcmp(argv[1], "--status") == 0) return available ? 0 : 3;
        if (argc == 2 && strcmp(argv[1], "--idle") == 0) return idle(YES);
        if (argc == 2 && strcmp(argv[1], "--idle-windowless") == 0) return idle(NO);
        if (argc >= 3 && strcmp(argv[1], "--run") == 0) {
            if (!available) return 3;
            return child(argv + 2);
        }
        if (argc >= 3 && strcmp(argv[1], "--observe") == 0) return child(argv + 2);
        return 64;
    }
}
