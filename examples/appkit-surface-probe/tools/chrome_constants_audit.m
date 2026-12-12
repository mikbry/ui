#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#include <stddef.h>
_Static_assert(sizeof(NSOperatingSystemVersion) == 24, "version size");
_Static_assert(_Alignof(NSOperatingSystemVersion) == 8, "version alignment");
_Static_assert(offsetof(NSOperatingSystemVersion, minorVersion) == 8, "version field");
_Static_assert(offsetof(NSOperatingSystemVersion, patchVersion) == 16, "version field");
_Static_assert(sizeof(NSRect) == 32 && sizeof(NSPoint) == 16 && sizeof(NSSize) == 16, "geometry");
_Static_assert(NSWindowStyleMaskFullSizeContentView == (1 << 15), "full content");
_Static_assert(NSWindowTitleVisible == 0 && NSWindowTitleHidden == 1, "title visibility");
_Static_assert(NSWindowCloseButton == 0 && NSWindowMiniaturizeButton == 1 && NSWindowZoomButton == 2, "buttons");
_Static_assert(NSVisualEffectMaterialSidebar == 7 && NSVisualEffectMaterialContentBackground == 18, "materials");
_Static_assert(NSVisualEffectBlendingModeBehindWindow == 0 && NSVisualEffectBlendingModeWithinWindow == 1, "blend");
_Static_assert(NSVisualEffectStateFollowsWindowActiveState == 0 && NSVisualEffectStateActive == 1 && NSVisualEffectStateInactive == 2, "state");
_Static_assert(NSWindowBelow == -1 && NSEventTypeLeftMouseDown == 1, "ordering/input");
#if defined(__arm64__)
_Static_assert(__builtin_types_compatible_p(BOOL, bool), "arm BOOL");
#else
_Static_assert(__builtin_types_compatible_p(BOOL, signed char), "Intel BOOL");
#endif
