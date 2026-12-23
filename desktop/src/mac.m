// Iced 0.13 doesn't expose AppKit's application menus or magnify events.
// All application state and the command table stay in Rust.
#import <AppKit/AppKit.h>

// Finder delivers documents as Apple events, including during cold launch.
static void (*openDocument)(const char *);
@interface NodalabDocuments : NSObject
@end
@implementation NodalabDocuments
- (void)openDocuments:(NSAppleEventDescriptor *)event reply:(NSAppleEventDescriptor *)reply {
    NSAppleEventDescriptor *files = [event paramDescriptorForKeyword:keyDirectObject];
    for (NSInteger i = 1; i <= files.numberOfItems; ++i) {
        NSURL *url = [files descriptorAtIndex:i].fileURLValue;
        if (url.isFileURL && [url.pathExtension.lowercaseString isEqualToString:@"kpcb"]) {
            openDocument(url.fileSystemRepresentation);
        }
    }
}
@end
void nodalab_documents(void (*callback)(const char *)) {
    openDocument = callback;
    static NodalabDocuments *documents;
    documents = [NodalabDocuments new];
    [NSNotificationCenter.defaultCenter addObserverForName:NSApplicationWillFinishLaunchingNotification
        object:nil queue:nil usingBlock:^(NSNotification *notification) {
        [NSAppleEventManager.sharedAppleEventManager setEventHandler:documents
            andSelector:@selector(openDocuments:reply:) forEventClass:kCoreEventClass
            andEventID:kAEOpenDocuments];
    }];
}

typedef int (*SendEvent)(int, int, double, double, double);
static SendEvent sendEvent;
static __weak NSView *editor;
static __weak NSView *modalChart;
static __weak NSView *pcbViewer;
static __weak NSView *pcbModelEditor;

double nodalab_power_backing_scale(void) {
    NSWindow *window = modalChart.window;
    return window ? window.backingScaleFactor : 1.0;
}

void nodalab_editor(void *nsView) {
    NSView *view = (__bridge NSView *)nsView;
    editor = view;
    view.window.tabbingMode = NSWindowTabbingModeDisallowed;
}

// Return whether to consume this event. Exposed internally for headless tests
// of the same AppKit phase filtering and dispatch used by the live monitor.
int nodalab_pcb_input(SendEvent emit, int kind, int cancelled, int liveGesture,
                      int precise, int phased, int momentum,
                      double delta, double x, double y, double dx, double dy) {
    if (cancelled || momentum) return 1;
    if (kind == -5 || kind == -6) {
        return !liveGesture || emit(kind, 0, delta, x, y);
    }
    if (kind == -4 && (precise || phased)) {
        return emit(-4, precise ? 0 : 1, 0, dx, dy);
    }
    return 0; // ordinary wheel, including fractional line steps, goes to Iced
}

static int detachedPcbEvent(int group, int index, double delta, double x, double y) {
    return sendEvent(group, index + 2, delta, x, y);
}
static int detachedPcbModelEvent(int group, int index, double delta, double x, double y) {
    return sendEvent(group, index + 4, delta, x, y);
}
static NSEvent *canvasNavigation(NSEvent *event) {
    if (!sendEvent || !event.window) return event;
    // Bode and power charts live in a modal sheet; don't consult the
    // editor's layout or route gestures from any other modal or window.
    NSView *view = modalChart;
    const BOOL power = view.window == event.window && view.window.sheetParent == editor.window;
    const BOOL model = pcbModelEditor.window == event.window;
    const BOOL detached = pcbViewer.window == event.window;
    if (model || detached) {
        view = model ? pcbModelEditor : pcbViewer;
        if (view.window.attachedSheet) return event;
    } else if (!power) {
        view = editor;
        if (event.window != view.window || view.window.attachedSheet) return event;
    }
    // Pass scroll through Iced for the chart: the overlaid menus and
    // source list must retain priority over the graph beneath them.
    if (power && event.type != NSEventTypeMagnify) return event;
    const int route = model ? 4 : (detached ? 2 : (power ? 1 : 0));
    const NSRect bounds = view.bounds;
    const NSPoint p = [view convertPoint:event.locationInWindow fromView:nil];
    const double x = p.x - NSMinX(bounds);
    const double y = view.flipped ? p.y - NSMinY(bounds) : NSMaxY(bounds) - p.y;
    const int hit = sendEvent(-3, route, 0, x, y);
    if (!hit) return event;

    // The PCB viewer has its own gesture relay. Let every other view
    // keep its existing responder chain, including ordinary mouse wheels.
    if (hit == 2) {
        const BOOL scroll = event.type == NSEventTypeScrollWheel;
        const BOOL pinch = event.type == NSEventTypeMagnify;
        const int handled = nodalab_pcb_input(model ? detachedPcbModelEvent : (detached ? detachedPcbEvent : sendEvent), scroll ? -4 : (pinch ? -5 : -6),
            event.phase == NSEventPhaseCancelled,
            event.phase == NSEventPhaseChanged || event.phase == NSEventPhaseNone,
            scroll && event.hasPreciseScrollingDeltas, scroll && event.phase != NSEventPhaseNone,
            scroll && event.momentumPhase != NSEventPhaseNone,
            scroll ? 0 : (pinch ? event.magnification : event.rotation), x, y,
            scroll ? event.scrollingDeltaX : 0, scroll ? event.scrollingDeltaY : 0);
        return handled ? nil : event;
    }
    if (event.type == NSEventTypeRotate) {
        if (route != 0 || event.phase == NSEventPhaseCancelled) return event;
        return sendEvent(-7, route, event.rotation, x, y) ? nil : event;
    }

    // Iced 0.13 drops winit's PinchGesture and exposes Retina wheel pixels.
    // Take AppKit's gesture in view points before either conversion.
    if (event.type == NSEventTypeMagnify) {
        const double amount = event.magnification;
        if (event.phase == NSEventPhaseCancelled || amount <= -1 || !isfinite(amount) || amount == 0) {
            return nil;
        }
        return sendEvent(-1, route, log1p(amount), x, y) ? nil : event;
    }

    const BOOL momentum = event.momentumPhase != NSEventPhaseNone;
    const BOOL phased = momentum || event.phase != NSEventPhaseNone;
    const BOOL precise = event.hasPreciseScrollingDeltas;
    const BOOL modified = (event.modifierFlags & (NSEventModifierFlagCommand | NSEventModifierFlagControl)) != 0;
    static BOOL zoomDuringMomentum;
    if (!momentum) zoomDuringMomentum = modified;
    const BOOL zoom = momentum ? zoomDuringMomentum : modified;
    if (!precise && !phased && !zoom) return event; // ordinary mouse wheel follows Iced
    if (event.phase == NSEventPhaseCancelled || event.momentumPhase == NSEventPhaseCancelled) return nil;

    const double dx = event.scrollingDeltaX;
    const double dy = event.scrollingDeltaY;
    if (!isfinite(dx) || !isfinite(dy) || (dx == 0 && dy == 0)) return nil;
    if (zoom) {
        // The Qt reference zooms 15% per 120 angle units. For a precise
        // wheel the original maps 60 points to one such step.
        const double steps = precise ? trunc(dy * 2.0) / 120.0 : fmin(1.0, fmax(-1.0, event.deltaY * (10000.0 / 120.0)));
        return steps == 0 || sendEvent(-1, route, steps * log(1.15), x, y) ? nil : event;
    }
    const double points = precise ? 1.0 : 20.0;
    return sendEvent(-2, route, 0, dx * points, dy * points) ? nil : event;
}

@interface NodalabActions : NSObject
@end
@implementation NodalabActions
- (void)performAction:(NSMenuItem *)item {
    if (item.tag == -1) {
        [NSApp.keyWindow performClose:nil];
    } else {
        // A File/Edit action queued during the AppKit menu rebuild must not
        // act on the PCB behind the now-key 3D window.
        if (item.tag >= 100 && (pcbViewer.window.isKeyWindow || pcbModelEditor.window.isKeyWindow)) return;
        sendEvent((int)item.tag / 100, (int)item.tag % 100, 0, 0, 0);
    }
}
@end

// Keep editing shortcuts in the responder chain. Focused Iced inputs
// consume them before board actions; explicit menu clicks still work.
@interface EditorMenu : NSMenu
@end
@implementation EditorMenu
- (BOOL)performKeyEquivalent:(NSEvent *)event {
    if ((event.modifierFlags & NSEventModifierFlagCommand) &&
        [@[@"c", @"x", @"v", @"a", @"z", @"y", @"d", @"l", @"k", @"t", @"=", @"+", @"-", @"_"]
            containsObject:event.charactersIgnoringModifiers.lowercaseString]) {
        return NO;
    }
    return [super performKeyEquivalent:event];
}
@end

void nodalab_menu(const unsigned char *bytes, size_t size, SendEvent callback) {
    NSWindow.allowsAutomaticWindowTabbing = NO;
    NSData *data = [NSData dataWithBytes:bytes length:size];
    dispatch_async(dispatch_get_main_queue(), ^{
        static NodalabActions *actions;
        static id monitor;
        sendEvent = callback;
        if (!actions) actions = [NodalabActions new];

        if (!monitor) {
            monitor = [NSEvent addLocalMonitorForEventsMatchingMask:(NSEventMaskScrollWheel | NSEventMaskMagnify | NSEventMaskRotate)
                handler:^NSEvent *(NSEvent *event) { return canvasNavigation(event); }];
        }
        NSArray *groups = [NSJSONSerialization JSONObjectWithData:data options:0 error:NULL];
        if (!groups.count) return;
        NSMenu *bar = [EditorMenu new];
        for (NSArray *group in groups) {
            NSMenu *menu = [[NSMenu alloc] initWithTitle:group[0]];
            NSMenuItem *root = [bar addItemWithTitle:group[0] action:nil keyEquivalent:@""];
            root.submenu = menu;
            for (NSArray *spec in group[1]) {
                NSString *key = spec[1];
                BOOL shift = [key hasPrefix:@"+"];
                if (shift) key = [key substringFromIndex:1];
                NSInteger tag = [spec[2] integerValue];
                SEL selector = @selector(performAction:);
                if (tag == -2) selector = @selector(hide:);
                if (tag == -3) selector = @selector(performMiniaturize:);
                if (tag == -4) selector = @selector(performZoom:);
                if (tag == -5) selector = @selector(orderFrontStandardAboutPanel:);
                NSMenuItem *item = [menu addItemWithTitle:spec[0] action:selector keyEquivalent:key];
                item.tag = tag;
                if (spec.count > 3 && [spec[3] boolValue]) {
                    item.state = NSControlStateValueOn;
                }
                if (tag >= -1) item.target = actions;
                item.keyEquivalentModifierMask = NSEventModifierFlagCommand |
                    (shift ? NSEventModifierFlagShift : 0);
            }
        }
        NSApp.mainMenu = bar;
    });
}

// Iced creates these windows hidden. Set their role before AppKit orders
// them onscreen, including when the schematic occupies a full-screen Space.
void nodalab_panel(void *nsView, int role) {
    NSView *view = (__bridge NSView *)nsView;
    NSWindow *panel = view.window;
    if (role == 0) {
        if (view == modalChart) modalChart = nil;
        if (view == pcbViewer) pcbViewer = nil;
        if (view == pcbModelEditor) {
            pcbModelEditor = nil;
            if (panel.attachedSheet) [panel endSheet:panel.attachedSheet returnCode:NSModalResponseCancel];
        }
        if (panel.sheetParent) [panel.sheetParent endSheet:panel];
        if (panel.parentWindow) [panel.parentWindow removeChildWindow:panel];
        return;
    }
    NSWindow *parent = editor.window;
    panel.tabbingMode = NSWindowTabbingModeDisallowed;
    panel.collectionBehavior = NSWindowCollectionBehaviorFullScreenAuxiliary;
    if (role == 4 || role == 5) {
        // A normal, movable document preview; never attach it as a sheet
        // or as an always-above child of the schematic/PCB editor.
        if (role == 4) pcbViewer = view;
        else pcbModelEditor = view;
        if (panel.miniaturized) [panel deminiaturize:nil];
        [panel makeKeyAndOrderFront:nil];
        return;
    }
    panel.excludedFromWindowsMenu = YES;
    [panel standardWindowButton:NSWindowMiniaturizeButton].enabled = NO;
    [panel standardWindowButton:NSWindowZoomButton].enabled = NO;
    if ((role == 1 || role == 3) && parent) {
        if (role == 3) modalChart = view;
        [parent beginSheet:panel completionHandler:nil];
        return;
    }
    if (parent) {
        NSRect r = parent.frame;
        CGFloat offset = 22 * parent.childWindows.count;
        NSPoint origin = NSMakePoint(NSMidX(r) - NSWidth(panel.frame)/2 + offset,
                                     NSMidY(r) - NSHeight(panel.frame)/2 - offset);
        NSRect frame = panel.frame;
        frame.origin = origin;
        [panel setFrame:[panel constrainFrameRect:frame toScreen:parent.screen] display:NO];
        [parent addChildWindow:panel ordered:NSWindowAbove];
    }
    [panel makeKeyAndOrderFront:nil];
}

void nodalab_context(const unsigned char *bytes, size_t size) {
    NSData *data = [NSData dataWithBytes:bytes length:size];
    NSPoint point = [editor convertPoint:editor.window.mouseLocationOutsideOfEventStream fromView:nil];
    dispatch_async(dispatch_get_main_queue(), ^{
        if (!editor.window || editor.window.attachedSheet) return;
        NSArray *groups = [NSJSONSerialization JSONObjectWithData:data options:0 error:NULL];
        __attribute__((objc_precise_lifetime)) NodalabActions *target = [NodalabActions new];
        NSMenu *popup = [NSMenu new], *probes = [NSMenu new];
        for (NSUInteger i=0; i<2; ++i) {
            NSMenu *menu = i ? probes : popup;
            for (NSArray *row in groups[i]) {
                NSMenuItem *item = [menu addItemWithTitle:row[0] action:@selector(performAction:) keyEquivalent:@""];
                item.tag = [row[1] integerValue];
                item.target = target;
                item.state = [row[2] boolValue] ? NSControlStateValueOn : NSControlStateValueOff;
                if ([row[3] boolValue]) item.submenu = probes;
            }
        }
        [popup popUpMenuPositioningItem:nil atLocation:point inView:editor];
    });
}

#include "print.m"
