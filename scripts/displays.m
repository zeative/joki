// A fake second display for tests on CI. The machine has only one, while many users have two. clang
// -framework Cocoa -o displays displays.m && ./displays &
#import <Cocoa/Cocoa.h>

@interface NSObject (VirtualDisplay)
- (id)initWithWidth:(NSUInteger)w height:(NSUInteger)h refreshRate:(double)r;
- (id)initWithDescriptor:(id)d;
- (BOOL)applySettings:(id)s;
@end

int main(void) {
  @autoreleasepool {
    [NSApplication sharedApplication];
    id d = [NSClassFromString(@"CGVirtualDisplayDescriptor") new];
    if (!d) { puts("fake display not supported"); return 2; }
    [d setValue:dispatch_get_main_queue() forKey:@"queue"];
    [d setValue:@"Second display" forKey:@"name"];
    [d setValue:@1920 forKey:@"maxPixelsWide"];
    [d setValue:@1080 forKey:@"maxPixelsHigh"];
    [d setValue:[NSValue valueWithSize:NSMakeSize(530, 300)] forKey:@"sizeInMillimeters"];
    [d setValue:@0x1234 forKey:@"productID"];
    [d setValue:@0x3456 forKey:@"vendorID"];
    [d setValue:@1 forKey:@"serialNum"];
    id screen = [[NSClassFromString(@"CGVirtualDisplay") alloc] initWithDescriptor:d];
    id s = [NSClassFromString(@"CGVirtualDisplaySettings") new];
    id mode = [[NSClassFromString(@"CGVirtualDisplayMode") alloc] initWithWidth:1920 height:1080 refreshRate:60];
    [s setValue:@0 forKey:@"hiDPI"];
    [s setValue:@[ mode ] forKey:@"modes"];
    BOOL ok = [screen applySettings:s];
    printf("second display: %s\n", ok ? "on" : "failed");
    fflush(stdout);
    if (!ok) return 2;
    [[NSRunLoop mainRunLoop] run];
  }
}
