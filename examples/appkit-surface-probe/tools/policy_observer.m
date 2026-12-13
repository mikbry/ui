// Opt-in diagnostic dylib, never linked into the probe. Forward each call once
// and return its original result, including a policy mismatch. Extra observation
// changes timing, so untouched executable controls must also be retained.
#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>
#import <execinfo.h>
#import <objc/runtime.h>
#import <stdatomic.h>
#import <sys/sysctl.h>
#import <unistd.h>

static NSInteger (*readPolicy)(id, SEL);
static BOOL (*writePolicy)(id, SEL, NSInteger);
static _Atomic NSInteger previous = -99;
static _Atomic unsigned setters, transforms;

static void snapshot(id app, const char *why, NSInteger policy) {
    if (!NSThread.isMainThread) {
        fprintf(stderr, "policy_observer pid=%d %s policy=%ld off-main-thread\n", getpid(), why, (long)policy);
        return;
    }
    NSRunningApplication *running = NSRunningApplication.currentApplication;
    fprintf(stderr, "policy_observer pid=%d %s app=%p class=%s singleton=%p policy=%ld running=%ld active=%d frontPid=%d windows=%lu setters=%u transforms=%u\n",
        getpid(), why, app, object_getClassName(app), NSApp, (long)policy,
        (long)running.activationPolicy, [app isActive],
        NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier,
        (unsigned long)[app windows].count, atomic_load(&setters), atomic_load(&transforms));
    for (NSWindow *window in [app windows]) {
        fprintf(stderr, "policy_observer window=%p number=%ld visible=%d key=%d main=%d releasedWhenClosed=%d delegate=%p content=%p\n",
            window, (long)window.windowNumber, window.visible, window.keyWindow,
            window.mainWindow, window.releasedWhenClosed, window.delegate, window.contentView);
    }
}

static NSInteger policy(id app, SEL selector) {
    NSInteger value = readPolicy(app, selector);
    if (value != atomic_exchange(&previous, value)) {
        snapshot(app, "getter-transition", value);
        void *frames[40];
        int count = backtrace(frames, 40);
        backtrace_symbols_fd(frames, count, STDERR_FILENO);
    }
    return value;
}

static BOOL setPolicy(id app, SEL selector, NSInteger value) {
    atomic_fetch_add(&setters, 1);
    fprintf(stderr, "policy_observer setter pid=%d requested=%ld\n", getpid(), (long)value);
    return writePolicy(app, selector, value);
}

static OSStatus transform(const ProcessSerialNumber *process, ProcessApplicationTransformState state) {
    atomic_fetch_add(&transforms, 1);
    fprintf(stderr, "policy_observer transform pid=%d process=%u:%u state=%u\n",
        getpid(), process->highLongOfPSN, process->lowLongOfPSN, (unsigned)state);
    // This historical public SDK entry is used only to observe AppKit's launch
    // transform. It is not a proposed native backend API.
    OSStatus result = TransformProcessType(process, state);
    fprintf(stderr, "policy_observer transform-result=%d\n", result);
    return result;
}

__attribute__((used)) static struct {
    const void *replacement, *original;
} interpose __attribute__((section("__DATA,__interpose"))) = {
    (const void *)transform, (const void *)TransformProcessType
};

__attribute__((constructor)) static void install(void) {
    int translated = 0;
    size_t size = sizeof(translated);
    int result = sysctlbyname("sysctl.proc_translated", &translated, &size, NULL, 0);
    fprintf(stderr, "policy_observer pid=%d translated=%d sysctl=%d\n", getpid(), translated, result);
    Method getter = class_getInstanceMethod(NSApplication.class, @selector(activationPolicy));
    Method setter = class_getInstanceMethod(NSApplication.class, @selector(setActivationPolicy:));
    readPolicy = (void *)method_setImplementation(getter, (IMP)policy);
    writePolicy = (void *)method_setImplementation(setter, (IMP)setPolicy);
}
