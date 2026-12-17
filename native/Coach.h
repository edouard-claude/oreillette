#import <Carbon/Carbon.h>

static atomic_bool paused, muted, extendCall, presentation;
static NSPanel *hint;
static NSTextField *hintLabel;

static NSView *hintMaterial(CGFloat radius) {
    if (@available(macOS 26.0, *)) {
        NSGlassEffectView *glass = [NSGlassEffectView new];
        glass.style = NSGlassEffectViewStyleRegular;
        glass.cornerRadius = radius;
        glass.contentView = [NSView new];
        [glass.contentView addSubview:hintLabel];
        return glass;
    }
    NSVisualEffectView *frost = [NSVisualEffectView new];
    frost.blendingMode = NSVisualEffectBlendingModeBehindWindow;
    frost.material = NSVisualEffectMaterialPopover;
    frost.state = NSVisualEffectStateActive;
    frost.wantsLayer = YES;
    frost.layer.cornerRadius = radius;
    frost.layer.masksToBounds = YES;
    [frost addSubview:hintLabel];
    return frost;
}

static NSScreen *chosen;
static NSUInteger revision;
static _Atomic double visibleSince;
static void hideHint(void){revision++;atomic_store(&visibleSince,0);[hint orderOut:nil];}
static void positionHint(void){
    NSScreen *screen=[NSScreen.screens containsObject:chosen]?chosen:NSScreen.mainScreen;
    NSRect area=screen.visibleFrame;
    NSSize size=hint.frame.size;
    if (size.width>area.size.width){hideHint();return;}
    [hint setFrameOrigin:NSMakePoint(NSMidX(area)-size.width/2,NSMaxY(area)-size.height-8)];
}
static void setMuted(bool value){
    atomic_store(&muted,value);
    if(value) hideHint();
}
static OSStatus shortcut(EventHandlerCallRef handler,EventRef event,void *context){
    setMuted(!atomic_load(&muted));
    return noErr;
}
bool menu_paused(void){return atomic_load(&paused);}
bool menu_muted(void){return atomic_load(&muted);}
bool menu_extend(void){return atomic_exchange(&extendCall,false);}
bool menu_presenting(void){return atomic_load(&presentation);}
bool menu_profile(void){return [NSUserDefaults.standardUserDefaults boolForKey:@"localCoach"];}
void menu_pause(bool value){atomic_store(&paused,value);}
void menu_hint(const char *text){
    @autoreleasepool {
        NSString *line=[NSString stringWithUTF8String:text];
        double deadline=NSProcessInfo.processInfo.systemUptime+4;
        dispatch_async(dispatch_get_main_queue(), ^{
            hideHint();
            double left=deadline-NSProcessInfo.processInfo.systemUptime;
            if(!line.length || menu_paused() || menu_muted() || atomic_load(&requestedStop) || left<=0)return;
            if(!hint){
                hint=[[NSPanel alloc] initWithContentRect:NSZeroRect styleMask:NSWindowStyleMaskBorderless|NSWindowStyleMaskNonactivatingPanel backing:NSBackingStoreBuffered defer:NO];
                hint.level=NSFloatingWindowLevel;
                hint.collectionBehavior=NSWindowCollectionBehaviorCanJoinAllSpaces|NSWindowCollectionBehaviorFullScreenAuxiliary;
                hint.ignoresMouseEvents=YES;
                hint.hidesOnDeactivate=NO;
                hint.opaque=NO;
                hint.backgroundColor=NSColor.clearColor;
                hint.hasShadow=YES;
                hintLabel=[NSTextField labelWithString:@""];
                hintLabel.font=[NSFont systemFontOfSize:23 weight:NSFontWeightSemibold];
                hintLabel.textColor=NSColor.labelColor;
            }
            hintLabel.stringValue=line;
            [hintLabel sizeToFit];
            NSSize size=hintLabel.frame.size;
            NSSize panelSize=NSMakeSize(ceil(size.width)+48,ceil(size.height)+24);
            if (!hintLabel.superview) hint.contentView=hintMaterial(panelSize.height/2);
            [hint setContentSize:panelSize];
            [hint.contentView layoutSubtreeIfNeeded];
            [hintLabel setFrameOrigin:NSMakePoint(24,12)];
            [hint invalidateShadow];
            NSUInteger token=revision;
            positionHint();
            if(token!=revision)return;
            [hint orderFrontRegardless];
            if(hint.isVisible) atomic_store(&visibleSince,NSProcessInfo.processInfo.systemUptime);
            dispatch_after(dispatch_time(DISPATCH_TIME_NOW,left*NSEC_PER_SEC),dispatch_get_main_queue(),^{if(token==revision)hideHint();});
        });
    }
}

double menu_visible_since(void){double t=atomic_load(&visibleSince);return t>0?NSProcessInfo.processInfo.systemUptime-t:-1;}
