// Self-contained declarations for parser/ABI tests; no SDK imports.
#if defined(__arm64__)
typedef _Bool BOOL;
#else
typedef signed char BOOL;
#endif
typedef long NSInteger;
typedef unsigned long NSUInteger;
typedef double CGFloat;
typedef struct CGPoint { CGFloat x, y; } CGPoint;
typedef struct CGSize { CGFloat width, height; } CGSize;
typedef struct CGRect { CGPoint origin; CGSize size; } CGRect;
typedef CGRect NSRect;
typedef enum : NSUInteger { FixtureFlag = 1 } Flags;

@interface Fixture
- (BOOL)enabled;
- (NSRect)convert:(NSRect)value;
- (CGPoint)point;
- (void)resize:(CGSize)value;
- (id)event:(Flags)flags number:(NSInteger)number code:(unsigned short)code
    pressure:(float)pressure time:(double)time mask:(unsigned long long)mask;
+ (id)create:(const char *)text action:(SEL)action;
- (void)variadic:(id)first, ...;
- (void)block:(void (^)(void))callback;
- (void)function:(void (*)(void))callback;
- (void)pointer:(int *)pointer;
- (long double)extended;
@end
@interface Fixture (Extra)
- (void)finish;
@end
struct Unknown { double x, y; };
@interface Fixture (Unsupported)
- (struct Unknown)unknown;
@end
