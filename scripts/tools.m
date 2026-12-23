// A place to try Joki's general tools: Open and Save dialogs, files dropped onto a window, fields
// that reject pasting, and buttons that must not get stuck. Everything received is written to a
// file.
//   tools <note file>
#import <Cocoa/Cocoa.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

static NSString *out; static NSMutableDictionary *got;
static void put(NSString *k, id v) { got[k] = v; [[NSJSONSerialization dataWithJSONObject:got options:0 error:nil] writeToFile:out atomically:YES]; }
static NSArray *paths(NSArray<NSURL *> *u) { NSMutableArray *a = [NSMutableArray new]; for (NSURL *x in u) [a addObject:x.path]; return a; }

/// A custom-drawn field: Accessibility cannot see its contents, and Cmd+V is not handled.
@interface OpaqueField : NSView
@end
@implementation OpaqueField { NSMutableString *s; }
- (BOOL)acceptsFirstResponder { return YES; }
- (BOOL)isFlipped { return YES; }
- (BOOL)isAccessibilityElement { return NO; }
- (NSArray *)accessibilityChildren { return @[]; }
- (void)mouseDown:(NSEvent *)e { [self.window makeFirstResponder:self]; put(@"click", @(e.modifierFlags & (NSEventModifierFlagCommand | NSEventModifierFlagShift | NSEventModifierFlagOption | NSEventModifierFlagControl))); }
- (BOOL)performKeyEquivalent:(NSEvent *)e { return self.window.firstResponder == self && (e.modifierFlags & NSEventModifierFlagCommand); }
- (void)flagsChanged:(NSEvent *)e { put(@"held", @(e.modifierFlags & (NSEventModifierFlagCommand | NSEventModifierFlagShift))); }
- (void)keyDown:(NSEvent *)e { if (!s) s = [NSMutableString new]; [s appendString:e.characters]; put(@"typed", s); self.needsDisplay = YES; }
- (void)drawRect:(NSRect)r { [[NSColor colorWithWhite:.12 alpha:1] setFill]; NSRectFill(self.bounds); [[NSColor whiteColor] set]; [(s ?: @"") drawAtPoint:NSMakePoint(16, 16) withAttributes:@{NSFontAttributeName: [NSFont systemFontOfSize:22], NSForegroundColorAttributeName: NSColor.whiteColor}]; }
@end

@interface DropZone : NSView
@end
@implementation DropZone
- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)i { return NSDragOperationCopy; }
- (NSDragOperation)draggingUpdated:(id<NSDraggingInfo>)i { return NSDragOperationCopy; }
- (BOOL)performDragOperation:(id<NSDraggingInfo>)i { put(@"dropped", paths([i.draggingPasteboard readObjectsForClasses:@[NSURL.class] options:nil])); return YES; }
- (void)drawRect:(NSRect)r { [[NSColor colorWithRed:.85 green:.9 blue:1 alpha:1] setFill]; NSRectFill(self.bounds); }
@end

@interface Controller : NSObject
@end
@implementation Controller
- (void)importFiles:(id)_ { NSOpenPanel *p = NSOpenPanel.openPanel; p.allowsMultipleSelection = YES; [p beginSheetModalForWindow:NSApp.windows.firstObject completionHandler:^(NSModalResponse r) { put(@"opened", r == NSModalResponseOK ? paths(p.URLs) : @[]); }]; }
- (void)saveAs:(id)_ { NSSavePanel *p = NSSavePanel.savePanel; p.nameFieldStringValue = @"untitled"; [p beginSheetModalForWindow:NSApp.windows.firstObject completionHandler:^(NSModalResponse r) { put(@"saved", r == NSModalResponseOK ? p.URL.path : @""); }]; }
@end

int main(int c, char **v) {
  @autoreleasepool {
    out = @(v[1]); got = [NSMutableDictionary new]; NSApplication *a = NSApplication.sharedApplication; [a setActivationPolicy:NSApplicationActivationPolicyRegular]; Controller *t = [Controller new];
    NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(80, 80, 860, 560) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO]; w.title = @"Tools"; NSView *b = w.contentView;
    NSButton *i = [NSButton buttonWithTitle:@"Import" target:t action:@selector(importFiles:)], *s = [NSButton buttonWithTitle:@"Save as" target:t action:@selector(saveAs:)]; i.frame = NSMakeRect(20, 510, 120, 32); s.frame = NSMakeRect(160, 510, 160, 32); [b addSubview:i]; [b addSubview:s];
    DropZone *d = [[DropZone alloc] initWithFrame:NSMakeRect(20, 260, 820, 230)]; [d registerForDraggedTypes:@[NSPasteboardTypeFileURL]]; [b addSubview:d];
    [b addSubview:[[OpaqueField alloc] initWithFrame:NSMakeRect(20, 20, 820, 220)]];
    [w makeKeyAndOrderFront:nil]; [a activateIgnoringOtherApps:YES]; [a run];
  }
}
