// Compile only against the exact local public SDK. Not linked or shipped.
#import <AppKit/AppKit.h>
#import <objc/runtime.h>
#import <objc/message.h>
#include <pthread.h>
#include <stddef.h>

#define CHECK(name, signature) _Static_assert(__builtin_types_compatible_p(__typeof__(&name), signature), #name)
CHECK(objc_getClass, Class (*)(const char *));
CHECK(sel_registerName, SEL (*)(const char *));
CHECK(objc_allocateClassPair, Class (*)(Class, const char *, size_t));
CHECK(objc_registerClassPair, void (*)(Class));
CHECK(class_addMethod, BOOL (*)(Class, SEL, IMP, const char *));
CHECK(pthread_main_np, int (*)(void));
CHECK(NSAccessibilityPostNotification, void (*)(id, NSAccessibilityNotificationName));
CHECK(NSAccessibilityFrameInView, NSRect (*)(NSView *, NSRect));
_Static_assert(sizeof(IMP) == sizeof(void *) && _Alignof(IMP) == _Alignof(void *), "IMP representation");
_Static_assert(sizeof(BOOL) == 1 && _Alignof(BOOL) == 1, "BOOL layout");
#if __arm64__
_Static_assert(OBJC_BOOL_IS_BOOL, "arm64 BOOL must be bool");
#elif __x86_64__
_Static_assert(!OBJC_BOOL_IS_BOOL, "Intel BOOL must be signed char");
// The raw message symbol is cast to the audited fixed signature in Rust.
CHECK(objc_msgSend_stret, void (*)(void));
#else
#error Unsupported architecture
#endif
CHECK(objc_msgSend, void (*)(void));
CHECK(objc_msgSendSuper, void (*)(void));
_Static_assert(sizeof(struct objc_super) == 16 && _Alignof(struct objc_super) == 8, "super layout");
_Static_assert(offsetof(struct objc_super, receiver) == 0 && offsetof(struct objc_super, super_class) == 8, "super fields");
_Static_assert(__builtin_types_compatible_p(__typeof__(NSAccessibilityButtonRole), NSString *const), "role");
_Static_assert(__builtin_types_compatible_p(__typeof__(NSAccessibilityGroupRole), NSString *const), "group");
_Static_assert(__builtin_types_compatible_p(__typeof__(NSAccessibilityStaticTextRole), NSString *const), "static text");
_Static_assert(__builtin_types_compatible_p(__typeof__(NSAccessibilityLayoutChangedNotification), NSString *const), "layout notification");
_Static_assert(__builtin_types_compatible_p(__typeof__(NSAccessibilityFocusedUIElementChangedNotification), NSString *const), "focus notification");
