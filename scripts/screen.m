// Gives the test machine a wide screen before a showcase is recorded: 16:9, with text that is still readable
// in a film. Retina if it can.
//   clang -framework Cocoa -o /tmp/screen scripts/screen.m && /tmp/screen [width]
#import <Cocoa/Cocoa.h>

int main(int argc, char **argv) {
  @autoreleasepool {
    long want = argc > 1 ? atol(argv[1]) : 1344;
    CGDirectDisplayID d = CGMainDisplayID();
    NSArray *all = CFBridgingRelease(CGDisplayCopyAllDisplayModes(d, (__bridge CFDictionaryRef)@{(__bridge id)kCGDisplayShowDuplicateLowResolutionModes : @YES}));
    CGDisplayModeRef best = NULL;
    long score = 0;
    for (id m in all) {
      CGDisplayModeRef mode = (__bridge CGDisplayModeRef)m;
      long w = CGDisplayModeGetWidth(mode), h = CGDisplayModeGetHeight(mode), dense = CGDisplayModeGetPixelWidth(mode) / w;
      printf("%ldx%ld@%ld ", w, h, dense);
      if (w < 1200 || w > 1920 || h * 16 != w * 9) continue;
      long s = dense * 10000 - labs(w - want);
      if (s > score) score = s, best = mode;
    }
    if (!best) return puts("\nno better screen"), 1;
    // `CGDisplaySetDisplayMode` is undone when this program ends.
    CGDisplayConfigRef change;
    CGBeginDisplayConfiguration(&change);
    CGConfigureDisplayWithDisplayMode(change, d, best, NULL);
    CGError e = CGCompleteDisplayConfiguration(change, kCGConfigureForSession);
    printf("\nscreen: %zux%zu@%zu, error %d\n", CGDisplayModeGetWidth(best), CGDisplayModeGetHeight(best), CGDisplayModeGetPixelWidth(best) / CGDisplayModeGetWidth(best), e);
    return e;
  }
}
