// A tiny paint app to practice on: one white sheet, a round brush, and the color of the standard
// macOS Colors panel. Every stroke is written to a file with its color and all of its points, so
// the drawing can be judged point by point.
//   easel <score file>
#import <Cocoa/Cocoa.h>

static NSString *out;

@interface Sheet : NSView
@end
@implementation Sheet { NSMutableArray<NSMutableDictionary *> *strokes; }
- (BOOL)isFlipped { return YES; }
- (BOOL)acceptsFirstMouse:(NSEvent *)e { return YES; }
- (NSString *)ink {
  NSColor *c = [NSColorPanel.sharedColorPanel.color colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
  return [NSString stringWithFormat:@"%02X%02X%02X", (int)round(c.redComponent * 255), (int)round(c.greenComponent * 255), (int)round(c.blueComponent * 255)];
}
- (void)add:(NSEvent *)e { NSPoint p = [self convertPoint:e.locationInWindow fromView:nil]; [strokes.lastObject[@"points"] addObject:@[@(p.x), @(p.y)]]; self.needsDisplay = YES; }
- (void)mouseDown:(NSEvent *)e { if (!strokes) strokes = [NSMutableArray new]; [strokes addObject:[@{@"color": self.ink, @"paint": NSColorPanel.sharedColorPanel.color, @"points": [NSMutableArray new]} mutableCopy]]; [self add:e]; }
- (void)mouseDragged:(NSEvent *)e { [self add:e]; }
- (void)mouseUp:(NSEvent *)e {
  [self add:e]; NSMutableArray *all = [NSMutableArray new];
  for (NSDictionary *s in strokes) [all addObject:@{@"color": s[@"color"], @"points": s[@"points"]}];
  [[NSJSONSerialization dataWithJSONObject:all options:0 error:nil] writeToFile:out atomically:YES];
}
- (void)drawRect:(NSRect)_ {
  [NSColor.whiteColor setFill]; NSRectFill(self.bounds);
  for (NSDictionary *s in strokes) {
    NSBezierPath *b = [NSBezierPath bezierPath]; b.lineWidth = 6; b.lineCapStyle = NSLineCapStyleRound; b.lineJoinStyle = NSLineJoinStyleRound; BOOL first = YES;
    for (NSArray *p in s[@"points"]) { NSPoint q = NSMakePoint([p[0] doubleValue], [p[1] doubleValue]); first ? [b moveToPoint:q] : [b lineToPoint:q]; first = NO; }
    [s[@"paint"] setStroke]; [b stroke];
  }
}
@end

int main(int c, char **v) {
  @autoreleasepool {
    out = @(v[1]); NSApplication *a = NSApplication.sharedApplication; [a setActivationPolicy:NSApplicationActivationPolicyRegular];
    NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(40, 260, 600, 400) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    w.title = @"Easel"; w.contentView = [[Sheet alloc] initWithFrame:NSMakeRect(0, 0, 600, 400)];
    // The panel opens on its sliders, the way the user would leave it.
    [NSColorPanel setPickerMode:NSColorPanelModeRGB]; NSColorPanel *p = NSColorPanel.sharedColorPanel; p.color = [NSColor colorWithSRGBRed:.5 green:.5 blue:.5 alpha:1];
    [p setFrameTopLeftPoint:NSMakePoint(680, 660)]; [p orderFront:nil];
    [w makeKeyAndOrderFront:nil]; [a activateIgnoringOtherApps:YES]; [a run];
  }
}
