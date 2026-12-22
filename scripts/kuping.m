// Kuping ruangan tiruan: rekam dari "BlackHole 16ch" dan kirim mentahnya ke room.py lewat 127.0.0.1.
// Harus app sendiri, karena macOS cuma ngasih hening ke program tanpa izin mikrofon.
#import <AudioToolbox/AudioToolbox.h>
#import <Foundation/Foundation.h>
#include <arpa/inet.h>
#include <sys/socket.h>

static int out;

static void heard(void *u, AudioQueueRef q, AudioQueueBufferRef b, const AudioTimeStamp *t, UInt32 n,
                  const AudioStreamPacketDescription *d) {
  if (write(out, b->mAudioData, b->mAudioDataByteSize) < 0) exit(0);
  AudioQueueEnqueueBuffer(q, b, 0, NULL);
}

int main(void) {
  signal(SIGPIPE, SIG_DFL);
  out = socket(AF_INET, SOCK_STREAM, 0);
  struct sockaddr_in to = {.sin_family = AF_INET, .sin_port = htons(8131), .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
  if (connect(out, (struct sockaddr *)&to, sizeof to)) return 1;
  AudioStreamBasicDescription f = {48000, kAudioFormatLinearPCM, kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked, 4, 1, 4, 1, 32, 0};
  AudioQueueRef q;
  OSStatus s = AudioQueueNewInput(&f, heard, NULL, NULL, NULL, 0, &q);
  CFStringRef device = CFSTR("BlackHole16ch_UID");
  if (!s) s = AudioQueueSetProperty(q, kAudioQueueProperty_CurrentDevice, &device, sizeof device);
  for (int i = 0; i < 6 && !s; i++) {
    AudioQueueBufferRef b;
    AudioQueueAllocateBuffer(q, 480 * 4, &b);
    AudioQueueEnqueueBuffer(q, b, 0, NULL);
  }
  if (!s) s = AudioQueueStart(q, NULL);
  if (s) return 2;
  CFRunLoopRun();
}
