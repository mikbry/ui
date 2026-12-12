// Compile only: public installed SDK, no generated binding used by Rust.
#import <AppKit/AppKit.h>
#import <objc/runtime.h>
#import <objc/message.h>
#include <stddef.h>
#define CHECK(fn, ...) _Static_assert(__builtin_types_compatible_p(__typeof__(&(fn)), __VA_ARGS__), #fn)
CHECK(objc_allocateClassPair, Class (*)(Class, const char *, size_t));
CHECK(objc_registerClassPair, void (*)(Class));
CHECK(objc_getProtocol, Protocol *(*)(const char *));
CHECK(class_addProtocol, BOOL (*)(Class, Protocol *));
CHECK(class_addIvar, BOOL (*)(Class, const char *, size_t, uint8_t, const char *));
CHECK(class_addMethod, BOOL (*)(Class, SEL, IMP, const char *));
CHECK(object_getInstanceVariable, Ivar (*)(id, const char *, void **));
CHECK(object_setInstanceVariable, Ivar (*)(id, const char *, void *));
_Static_assert(sizeof(NSRange) == 16 && _Alignof(NSRange) == 8, "NSRange layout");
_Static_assert(offsetof(NSRange, location) == 0 && offsetof(NSRange, length) == 8, "NSRange offsets");
_Static_assert(NSNotFound == __LONG_MAX__, "NSNotFound is NSIntegerMax");
_Static_assert(sizeof(NSPoint) == 16 && sizeof(NSRect) == 32 && sizeof(CGFloat) == 8, "geometry layout");
#if __arm64__
_Static_assert(__builtin_types_compatible_p(BOOL, bool), "arm64 BOOL");
#elif __x86_64__
_Static_assert(__builtin_types_compatible_p(BOOL, signed char), "Intel BOOL");
#else
#error unsupported ABI
#endif
