// Gives the test machine a sharper screen before a showcase is recorded: 1440x900 points, Retina if it can.
//   clang -framework Cocoa -o /tmp/screen scripts/screen.m && /tmp/screen
#import <Cocoa/Cocoa.h>

int main(void) {
  @autoreleasepool {
    CGDirectDisplayID d = CGMainDisplayID();
    NSArray *all = CFBridgingRelease(CGDisplayCopyAllDisplayModes(d, (__bridge CFDictionaryRef)@{(__bridge id)kCGDisplayShowDuplicateLowResolutionModes : @YES}));
    CGDisplayModeRef best = NULL;
    long score = 0;
    for (id m in all) {
      CGDisplayModeRef mode = (__bridge CGDisplayModeRef)m;
      long w = CGDisplayModeGetWidth(mode), h = CGDisplayModeGetHeight(mode), dense = CGDisplayModeGetPixelWidth(mode) / w;
      printf("%ldx%ld@%ld ", w, h, dense);
      if (w < 1200 || w > 1728 || h < 750) continue;
      long s = dense * 10000 - labs(w - 1440);
      if (s > score) score = s, best = mode;
    }
    if (!best) return puts("\nno better screen"), 1;
    CGError e = CGDisplaySetDisplayMode(d, best, NULL);
    printf("\nscreen: %zux%zu@%zu, error %d\n", CGDisplayModeGetWidth(best), CGDisplayModeGetHeight(best), CGDisplayModeGetPixelWidth(best) / CGDisplayModeGetWidth(best), e);
    return e;
  }
}
