// AppKit sends Finder opens before eframe creates its first window. Subscribe
// before run_native and extend only the missing methods on winit's delegate.
// Keep winit's delegate and launch/termination notifications intact.
#import <AppKit/AppKit.h>
#import <objc/runtime.h>

extern void patio_open(const char *path);
extern bool patio_quit(void);

// A window that is covered, minimised or hidden draws no frames, and only a frame opens a file or asks about unsaved changes.
static void bringForward(NSApplication *app) {
    // Still starting: winit activates the app once its menu is ready.
    if (app.windows.count == 0) return;
    [app unhide:nil];
    for (NSWindow *window in app.windows) {
        if (window.miniaturized) [window deminiaturize:nil];
        // macOS may refuse the activation below, but not this.
        if (window.visible) [window orderFrontRegardless];
    }
    [app activateIgnoringOtherApps:YES];
}

static void openFiles(id self, SEL selector, NSApplication *app, NSArray<NSString *> *files) {
    for (NSString *file in files) {
        const char *path = file.UTF8String;
        if (path) patio_open(path);
    }
    [app replyToOpenOrPrint:NSApplicationDelegateReplySuccess];
    bringForward(app);
}

static NSApplicationTerminateReply shouldTerminate(id self, SEL selector, NSApplication *app) {
    // With nothing to lose, quit at once: refusing would also stop the Mac from logging out or shutting down.
    if (patio_quit()) return NSTerminateNow;
    // Otherwise let the same asynchronous save/discard flow handle Dock and menu Quit.
    bringForward(app);
    return NSTerminateCancel;
}

void patio_observe_launch(void) {
    // main reads the command line itself. AppKit would open the same file a second time.
    [[NSUserDefaults standardUserDefaults] registerDefaults:@{@"NSTreatUnknownArgumentsAsOpen": @"NO"}];
    [[NSNotificationCenter defaultCenter]
        addObserverForName:NSApplicationWillFinishLaunchingNotification
        object:nil queue:nil usingBlock:^(NSNotification *note) {
            NSApplication *app = note.object;
            id<NSApplicationDelegate> delegate = app.delegate;
            if (!delegate) return;
            Class cls = [delegate class];
            Protocol *protocol = @protocol(NSApplicationDelegate);
            SEL open = @selector(application:openFiles:);
            SEL quit = @selector(applicationShouldTerminate:);
            if (![delegate respondsToSelector:open]) {
                class_addMethod(cls, open, (IMP)openFiles,
                    protocol_getMethodDescription(protocol, open, NO, YES).types);
            }
            if (![delegate respondsToSelector:quit]) {
                class_addMethod(cls, quit, (IMP)shouldTerminate,
                    protocol_getMethodDescription(protocol, quit, NO, YES).types);
            }
            // Refresh AppKit's cached optional delegate selectors.
            app.delegate = nil;
            app.delegate = delegate;
        }];
}
