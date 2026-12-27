// AppKit sends Finder opens before eframe creates its first window. Subscribe
// before run_native and extend only the missing methods on winit's delegate.
// Keep winit's delegate and launch/termination notifications intact.
#import <AppKit/AppKit.h>
#import <objc/runtime.h>

extern void patio_open(const char *path);
extern void patio_quit(void);

static void openFiles(id self, SEL selector, NSApplication *app, NSArray<NSString *> *files) {
    for (NSString *file in files) {
        const char *path = file.UTF8String;
        if (path) patio_open(path);
    }
    [app replyToOpenOrPrint:NSApplicationDelegateReplySuccess];
}

static NSApplicationTerminateReply shouldTerminate(id self, SEL selector, NSApplication *app) {
    // Let the same asynchronous save/discard flow handle Dock and menu Quit.
    patio_quit();
    return NSTerminateCancel;
}

void patio_observe_launch(void) {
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
