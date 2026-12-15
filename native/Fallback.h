#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <CoreMedia/CoreMedia.h>

// Only subscribe to audio output. No display frames are requested or retained.
@interface AudioFallback : NSObject<SCStreamOutput>
@property(nonatomic,assign) Sink sink;
@end
@implementation AudioFallback
- (void)stream:(SCStream *)stream didOutputSampleBuffer:(CMSampleBufferRef)sample ofType:(SCStreamOutputType)type {
    if (type != SCStreamOutputTypeAudio || !CMSampleBufferDataIsReady(sample)) return;
    const AudioStreamBasicDescription *fmt=CMAudioFormatDescriptionGetStreamBasicDescription(CMSampleBufferGetFormatDescription(sample));
    if (!fmt || fmt->mBitsPerChannel!=32 || !(fmt->mFormatFlags & kAudioFormatFlagIsFloat)) return;
    AudioBufferList buffers;
    CMBlockBufferRef block=NULL;
    OSStatus status=CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(sample,NULL,&buffers,sizeof(buffers),NULL,NULL,0,&block);
    if (!status && buffers.mNumberBuffers==1) {
        AudioBuffer b=buffers.mBuffers[0];
        self.sink(1,b.mData,b.mDataByteSize/sizeof(float),fmt->mSampleRate,b.mNumberChannels);
    }
    if (block) CFRelease(block);
}
@end
static SCStream *fallbackStream;
static AudioFallback *fallbackOutput;
static OSStatus fallback_start(Sink sink) {
    dispatch_semaphore_t sem=dispatch_semaphore_create(0);
    __block SCDisplay *display=nil;
    [SCShareableContent getShareableContentExcludingDesktopWindows:YES onScreenWindowsOnly:YES completionHandler:^(SCShareableContent *content,NSError *error){
        display=content.displays.firstObject;
        dispatch_semaphore_signal(sem);
    }];
    if (dispatch_semaphore_wait(sem,dispatch_time(DISPATCH_TIME_NOW,60*NSEC_PER_SEC)) || !display) return -5;
    SCContentFilter *filter=[[SCContentFilter alloc] initWithDisplay:display excludingWindows:@[]];
    SCStreamConfiguration *config=[SCStreamConfiguration new];
    config.capturesAudio=YES;
    config.channelCount=1;
    config.sampleRate=16000;
    config.excludesCurrentProcessAudio=YES;
    fallbackOutput=[AudioFallback new];
    fallbackOutput.sink=sink;
    fallbackStream=[[SCStream alloc] initWithFilter:filter configuration:config delegate:nil];
    if (![fallbackStream addStreamOutput:fallbackOutput type:SCStreamOutputTypeAudio sampleHandlerQueue:dispatch_queue_create("local.oreillette.audio",DISPATCH_QUEUE_SERIAL) error:NULL]) return -6;
    __block BOOL ok=NO;
    [fallbackStream startCaptureWithCompletionHandler:^(NSError *error){
        ok=error==nil;
        dispatch_semaphore_signal(sem);
    }];
    if (dispatch_semaphore_wait(sem,dispatch_time(DISPATCH_TIME_NOW,10*NSEC_PER_SEC))) return -7;
    return ok?0:-8;
}
static void fallback_stop(void) {
    if (fallbackStream) {
        [fallbackStream stopCaptureWithCompletionHandler:nil];
        fallbackStream=nil;
        fallbackOutput=nil;
    }
}
