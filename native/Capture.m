#import <CoreAudio/AudioHardwareTapping.h>
#import <CoreAudio/CATapDescription.h>
#import <AVFoundation/AVFoundation.h>
#import <CoreAudio/CoreAudio.h>

typedef void (*Sink)(int, const float *, size_t, double, unsigned);
#import "Fallback.h"
static AudioObjectID tap, device;
static AudioDeviceIOProcID proc;
static AVAudioEngine *engine;

void finish_capture(void) {
    fallback_stop();
    if (proc) {
        AudioDeviceStop(device, proc);
        AudioDeviceDestroyIOProcID(device, proc);
        proc = NULL;
    }
    if (device) AudioHardwareDestroyAggregateDevice(device);
    if (tap) AudioHardwareDestroyProcessTap(tap);
    tap = device = 0;
    if (engine) {
        [engine stop];
        [engine.inputNode removeTapOnBus:0];
        engine = nil;
    }
}

static OSStatus system_start(Sink sink) {
    CATapDescription *desc = [[CATapDescription alloc] initStereoGlobalTapButExcludeProcesses:@[]];
    desc.privateTap = YES;
    OSStatus s = AudioHardwareCreateProcessTap(desc, &tap);
    if (s) return s;
    AudioStreamBasicDescription format = {0};
    UInt32 size = sizeof(format);
    AudioObjectPropertyAddress address = {kAudioTapPropertyFormat, kAudioObjectPropertyScopeGlobal, 0};
    s = AudioObjectGetPropertyData(tap, &address, 0, NULL, &size, &format);
    if (s) return s;
    if (!(format.mFormatFlags & kAudioFormatFlagIsFloat) || format.mBitsPerChannel != 32) return -2;
    NSDictionary *config = @{
        @kAudioAggregateDeviceNameKey: @"Oreillette",
        @kAudioAggregateDeviceUIDKey: NSUUID.UUID.UUIDString,
        @kAudioAggregateDeviceIsPrivateKey: @YES,
        @kAudioAggregateDeviceTapAutoStartKey: @YES,
        @kAudioAggregateDeviceTapListKey: @[@{@kAudioSubTapUIDKey: desc.UUID.UUIDString,
                                              @kAudioSubTapDriftCompensationKey: @YES}]
    };
    s = AudioHardwareCreateAggregateDevice((__bridge CFDictionaryRef)config, &device);
    if (s) return s;
    s = AudioDeviceCreateIOProcIDWithBlock(&proc, device, NULL,
        ^(const AudioTimeStamp *now, const AudioBufferList *input, const AudioTimeStamp *at,
          AudioBufferList *out, const AudioTimeStamp *end) {
            if (!input->mNumberBuffers) return;
            AudioBuffer b = input->mBuffers[0];
            if (b.mData && b.mNumberChannels)
                sink(1, b.mData, b.mDataByteSize / sizeof(float), format.mSampleRate, b.mNumberChannels);
        });
    return s ?: AudioDeviceStart(device, proc);
}

int begin_capture(Sink sink) {
    @autoreleasepool {
        if ([AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio] == AVAuthorizationStatusNotDetermined) {
            dispatch_semaphore_t sem = dispatch_semaphore_create(0);
            [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio completionHandler:^(BOOL ok){
                dispatch_semaphore_signal(sem);
            }];
            dispatch_semaphore_wait(sem, DISPATCH_TIME_FOREVER);
        }
        if ([AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio] != AVAuthorizationStatusAuthorized) return -1;
        OSStatus s = system_start(sink);
        if (s) { finish_capture(); s = fallback_start(sink); if (s) return s; }
        engine = [AVAudioEngine new];
        AVAudioFormat *fmt = [engine.inputNode outputFormatForBus:0];
        if (!fmt.channelCount || !fmt.sampleRate || fmt.commonFormat != AVAudioPCMFormatFloat32) {
            engine = nil;
            return -3;
        }
        [engine.inputNode installTapOnBus:0 bufferSize:1024 format:fmt block:^(AVAudioPCMBuffer *b, AVAudioTime *when) {
            sink(0, b.floatChannelData[0], b.frameLength, fmt.sampleRate, 1);
        }];
        NSError *error = nil;
        if (![engine startAndReturnError:&error]) {
            NSLog(@"%@", error);
            return -4;
        }
        return 0;
    }
}

#import <AppKit/AppKit.h>
#import <stdatomic.h>

static atomic_bool requestedStop;
@interface OreilletteMenu : NSObject
@property(nonatomic,strong) NSStatusItem *item;
@property(nonatomic,copy) NSString *file;
@end
@implementation OreilletteMenu
- (void)stopCapture:(id)sender { atomic_store(&requestedStop,true); }
- (void)openTranscript:(id)sender {
    if (self.file.length) [NSWorkspace.sharedWorkspace activateFileViewerSelectingURLs:@[[NSURL fileURLWithPath:self.file]]];
}
@end
static OreilletteMenu *menuOwner;
bool menu_stopped(void){return atomic_load(&requestedStop);}
void menu_update(int mode,const char *label,const char *levels,const char *phrase,const char *path) {
    @autoreleasepool {
        NSString *title=[NSString stringWithUTF8String:label];
        NSString *meters=[NSString stringWithUTF8String:levels];
        NSString *last=[NSString stringWithUTF8String:phrase];
        NSString *file=[NSString stringWithUTF8String:path];
        dispatch_async(dispatch_get_main_queue(), ^{
            NSStatusBarButton *button=menuOwner.item.button;
            NSColor *color=mode==1?NSColor.systemRedColor:mode==2?NSColor.systemOrangeColor:NSColor.systemGrayColor;
            button.attributedTitle=[[NSAttributedString alloc] initWithString:@"●" attributes:@{NSForegroundColorAttributeName:color}];
            button.toolTip=title;
            menuOwner.file=file;
            NSMenu *menu=menuOwner.item.menu;
            [menu itemAtIndex:0].title=title;
            [menu itemAtIndex:1].title=meters;
            [menu itemAtIndex:2].title=last.length?last:@"…";
        });
    }
}
void menu_exit(void){
    dispatch_async(dispatch_get_main_queue(), ^{
        [NSStatusBar.systemStatusBar removeStatusItem:menuOwner.item];
        [NSApp stop:nil];
        [NSApp postEvent:[NSEvent otherEventWithType:NSEventTypeApplicationDefined location:NSZeroPoint modifierFlags:0 timestamp:0 windowNumber:0 context:nil subtype:0 data1:0 data2:0] atStart:NO];
    });
}
void menu_run(void){
    @autoreleasepool {
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        menuOwner=[OreilletteMenu new];
        menuOwner.item=[NSStatusBar.systemStatusBar statusItemWithLength:NSVariableStatusItemLength];
        menuOwner.item.button.image=[NSImage imageWithSystemSymbolName:@"headphones" accessibilityDescription:@"Oreillette"];
        menuOwner.item.button.imagePosition=NSImageLeft;
        NSMenu *menu=[NSMenu new];
        for (int i=0;i<3;i++) [menu addItemWithTitle:@"…" action:nil keyEquivalent:@""];
        [menu addItem:NSMenuItem.separatorItem];
        [menu addItemWithTitle:@"Ouvrir le transcript" action:@selector(openTranscript:) keyEquivalent:@""].target=menuOwner;
        [menu addItemWithTitle:@"Arrêter" action:@selector(stopCapture:) keyEquivalent:@""].target=menuOwner;
        menuOwner.item.menu=menu;
        menu_update(0,"Oreillette","Démarrage…","","");
        [NSApp run];
    }
}

static AudioObjectID default_device(AudioObjectPropertySelector selector) {
    AudioObjectID value=0;
    UInt32 size=sizeof(value);
    AudioObjectPropertyAddress a={selector,kAudioObjectPropertyScopeGlobal,0};
    AudioObjectGetPropertyData(kAudioObjectSystemObject,&a,0,NULL,&size,&value);
    return value;
}
uint64_t devices(void){
    return ((uint64_t)default_device(kAudioHardwarePropertyDefaultInputDevice)<<32)
         | default_device(kAudioHardwarePropertyDefaultOutputDevice);
}
