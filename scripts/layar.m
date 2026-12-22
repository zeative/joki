// Layar kedua tiruan buat tes di CI. Mesinnya cuma punya satu, padahal banyak user punya dua.
// clang -framework Cocoa -o layar layar.m && ./layar &
#import <Cocoa/Cocoa.h>

@interface NSObject (Layar)
- (id)initWithWidth:(NSUInteger)w height:(NSUInteger)h refreshRate:(double)r;
- (id)initWithDescriptor:(id)d;
- (BOOL)applySettings:(id)s;
@end

int main(void) {
  @autoreleasepool {
    [NSApplication sharedApplication];
    id d = [NSClassFromString(@"CGVirtualDisplayDescriptor") new];
    if (!d) { puts("layar tiruan nggak didukung"); return 2; }
    [d setValue:dispatch_get_main_queue() forKey:@"queue"];
    [d setValue:@"Layar kedua" forKey:@"name"];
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
    printf("layar kedua: %s\n", ok ? "nyala" : "gagal");
    fflush(stdout);
    if (!ok) return 2;
    [[NSRunLoop mainRunLoop] run];
  }
}
