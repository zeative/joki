// A place to practice reflexes: appearing targets, archery and a time indicator. Drawn 60 times per
// second, and the score is written to a file, so the app itself is what gets judged.
//   latihan nongol|panah|waktu|raket|angin <score file>
// "angin" (wind): the arrow is carried by the wind by a fixed distance. Three arrows make one
// round, and it is won if the total is 24. Whoever does not know this will certainly lose the first
// round.
#import <Cocoa/Cocoa.h>

static NSString *mode, *out;
static NSMutableArray *score;

@interface Papan : NSView
@end
@implementation Papan {
  double t0, born, last, fly, padX, ballX, ballY, vx, vy;
  NSPoint spot, grab, mouse, land;
  int n, total, shots; BOOL alive, down, left, right; NSMutableArray *holes;
}
- (double)t { return CACurrentMediaTime() - t0; }
- (BOOL)isFlipped { return YES; }
- (BOOL)acceptsFirstResponder { return YES; }
- (BOOL)acceptsFirstMouse:(NSEvent *)e { return YES; }
- (void)start { t0 = CACurrentMediaTime(); ballX = 300; ballY = 100; vx = 330; vy = 390; padX = 400; srand(4);
  [NSTimer scheduledTimerWithTimeInterval:1 / 60.0 repeats:YES block:^(NSTimer *_) { [self tick]; self.needsDisplay = YES; }]; }
- (void)add:(NSDictionary *)x { NSMutableDictionary *d = [x mutableCopy]; d[@"jam"] = @(NSDate.date.timeIntervalSince1970); [score addObject:d]; [[NSJSONSerialization dataWithJSONObject:score options:0 error:nil] writeToFile:out atomically:YES]; }
- (void)tick {
  double t = self.t, dt = t - last; last = t; NSSize s = self.bounds.size;
  if ([mode isEqual:@"nongol"]) {
    if (alive && t - born > 0.75) { alive = NO; [self add:@{@"kena": @0}]; born = t; }
    if (!alive && t - born > 0.35 && t > 1) { alive = YES; born = t; n++; spot = NSMakePoint(80 + rand() % (int)(s.width - 160), 80 + rand() % (int)(s.height - 160)); }
  } else if ([mode isEqual:@"raket"]) {
    padX += ((right ? 1 : 0) - (left ? 1 : 0)) * 620 * dt; padX = MAX(60, MIN(s.width - 60, padX));
    ballX += vx * dt; ballY += vy * dt;
    if (ballX < 12 || ballX > s.width - 12) { vx = -vx; ballX = MAX(12, MIN(s.width - 12, ballX)); }
    if (ballY < 12) { vy = fabs(vy); }
    if (vy > 0 && ballY > s.height - 60) { BOOL hit = fabs(ballX - padX) < 62; [self add:@{@"kena": @(hit), @"jarak": @(fabs(ballX - padX))}]; vy = -fabs(vy); }
  }
}
- (NSPoint)sight { double t = self.t; NSPoint p = NSMakePoint(560, 400);
  double k = down ? 0.62 : 0; p.x += (mouse.x - grab.x) * k + 9 * sin(t * 4.1) + 3 * sin(t * 11); p.y += (mouse.y - grab.y) * k + 8 * sin(t * 3.3 + 1) + 3 * cos(t * 9); return p; }
- (double)needle { return self.bounds.size.width / 2 + self.bounds.size.width * 0.4 * sin(self.t * 2.3); }
static void ring(NSPoint p, double r, double w, NSColor *c) { NSBezierPath *b = [NSBezierPath bezierPathWithOvalInRect:NSMakeRect(p.x - r, p.y - r, 2 * r, 2 * r)]; if (w) { b.lineWidth = w; [c setStroke]; [b stroke]; } else { [c setFill]; [b fill]; } }
- (void)drawRect:(NSRect)_ {
  NSSize s = self.bounds.size; [[NSColor colorWithRed:.36 green:.62 blue:.78 alpha:1] setFill]; NSRectFill(self.bounds);
  [[NSColor colorWithRed:.3 green:.6 blue:.32 alpha:1] setFill]; NSRectFill(NSMakeRect(0, s.height * .55, s.width, s.height));
  srand(9); for (int i = 0; i < 160; i++) { [[NSColor colorWithRed:.2 + (rand() % 20) / 100. green:.45 + (rand() % 30) / 100. blue:.2 alpha:1] setFill]; NSRectFill(NSMakeRect(rand() % (int)s.width, s.height * .5 + rand() % (int)(s.height * .5), 14, 5)); }
  NSColor *red = [NSColor colorWithRed:.94 green:.23 blue:.19 alpha:1];
  if ([mode isEqual:@"nongol"] && alive) ring(spot, 16, 0, red);
  if ([mode isEqual:@"panah"] || [mode isEqual:@"angin"]) {
    NSPoint g = NSMakePoint(380, 300); NSColor *c[] = {NSColor.whiteColor, NSColor.blackColor, [NSColor colorWithRed:.1 green:.5 blue:.9 alpha:1], red, NSColor.yellowColor};
    for (int i = 0; i < 5; i++) ring(g, 40 - i * 8, 0, c[i]);
    if (self.t - fly < 1.2) ring(land, 4, 0, NSColor.magentaColor);
    NSPoint p = [self sight]; ring(p, 24, 5, [NSColor colorWithWhite:.06 alpha:1]); [[NSColor colorWithWhite:.06 alpha:1] setFill]; NSRectFill(NSMakeRect(p.x + 26, p.y - 2, 60, 4));
  }
  if ([mode isEqual:@"angin"]) {
    for (NSValue *h in holes) ring(h.pointValue, 4, 0, NSColor.magentaColor);
    NSString *say = shots < 3 ? [NSString stringWithFormat:@"Panah %d dari 3   Skor %d   Menang kalau 24", shots + 1, total] : [NSString stringWithFormat:@"%@   Skor %d   Klik buat babak baru", total >= 24 ? @"MENANG" : @"KALAH", total];
    [say drawAtPoint:NSMakePoint(24, 20) withAttributes:@{NSFontAttributeName: [NSFont boldSystemFontOfSize:26], NSForegroundColorAttributeName: NSColor.whiteColor}];
  }
  if ([mode isEqual:@"waktu"]) { double m = s.width / 2; [NSColor.blackColor setFill]; NSRectFill(NSMakeRect(m - s.width * .42, 180, s.width * .84, 60)); [NSColor.greenColor setFill]; NSRectFill(NSMakeRect(m - 26, 180, 52, 60)); ring(NSMakePoint([self needle], 210), 11, 0, NSColor.whiteColor); }
  if ([mode isEqual:@"raket"]) { ring(NSMakePoint(ballX, ballY), 11, 0, red); [[NSColor colorWithRed:.18 green:.36 blue:1 alpha:1] setFill]; NSRectFill(NSMakeRect(padX - 55, s.height - 46, 110, 14)); }
}
- (void)mouseDown:(NSEvent *)e { if (!holes) holes = [NSMutableArray new]; if ([mode isEqual:@"angin"] && shots >= 3) { shots = total = 0; [holes removeAllObjects]; return; } grab = mouse = [self convertPoint:e.locationInWindow fromView:nil]; down = YES;
  if ([mode isEqual:@"nongol"]) { double d = hypot(mouse.x - spot.x, mouse.y - spot.y); BOOL hit = alive && d <= 18; [self add:@{@"kena": @(hit), @"jarak": @(d), @"ms": @((self.t - born) * 1000)}]; if (hit) { alive = NO; born = self.t; } } }
- (void)mouseDragged:(NSEvent *)e { mouse = [self convertPoint:e.locationInWindow fromView:nil]; }
- (void)mouseUp:(NSEvent *)e {
  if ([mode isEqual:@"angin"] && down && shots < 3) {
    mouse = [self convertPoint:e.locationInWindow fromView:nil]; NSPoint p = [self sight]; land = NSMakePoint(p.x + 27, p.y - 13); [holes addObject:[NSValue valueWithPoint:land]];
    double d = hypot(land.x - 380, land.y - 300); int point = d < 8 ? 10 : d < 16 ? 9 : d < 24 ? 7 : d < 32 ? 5 : d < 40 ? 3 : 0; total += point; shots++;
    [self add:@{@"jarak": @(d), @"nilai": @(point), @"panah": @(shots), @"total": @(total)}];
  }
  if ([mode isEqual:@"panah"]) { mouse = [self convertPoint:e.locationInWindow fromView:nil]; land = [self sight]; fly = self.t; [self add:@{@"jarak": @(hypot(land.x - 380, land.y - 300))}]; } down = NO; }
// A positive "telat" (late) means it was pressed after passing the center.
- (void)keyDown:(NSEvent *)e { if (e.keyCode == 49 && !e.isARepeat) { double d = [self needle] - self.bounds.size.width / 2; [self add:@{@"jarak": @(fabs(d)), @"telat": @(cos(self.t * 2.3) > 0 ? d : -d)}]; } if (e.keyCode == 123) left = YES; if (e.keyCode == 124) right = YES; }
- (void)keyUp:(NSEvent *)e { if (e.keyCode == 123) left = NO; if (e.keyCode == 124) right = NO; }
@end

int main(int c, char **v) {
  @autoreleasepool {
    mode = @(v[1]); out = @(v[2]); score = [NSMutableArray new]; NSApplication *a = NSApplication.sharedApplication; [a setActivationPolicy:NSApplicationActivationPolicyRegular];
    NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(60, 60, 900, 600) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    w.title = @"Latihan"; Papan *p = [[Papan alloc] initWithFrame:NSMakeRect(0, 0, 900, 600)]; w.contentView = p; [w makeKeyAndOrderFront:nil]; [w makeFirstResponder:p]; [a activateIgnoringOtherApps:YES]; [p start]; [a run];
  }
}
