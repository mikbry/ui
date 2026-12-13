// Compile-only signature for the controlled notification callback. The SDK's
// addObserver:selector:name:object: contract supplies one NSNotification *.
#import <AppKit/AppKit.h>
@interface Mikui605NotificationObserverAudit : NSObject
- (void)observeNotification:(NSNotification *)notification;
@end
