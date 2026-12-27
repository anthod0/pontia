import workletUrl from "./pcm.worklet.ts?worker&url";
import { frameSize, rate } from "./detection";

export function supportsVoiceInput() {
  return (
    typeof navigator !== "undefined" &&
    !!navigator.mediaDevices?.getUserMedia &&
    typeof AudioContext !== "undefined" &&
    (typeof AudioWorkletNode !== "undefined" ||
      "createScriptProcessor" in AudioContext.prototype) &&
    typeof Worker !== "undefined" &&
    typeof caches !== "undefined" &&
    typeof DecompressionStream !== "undefined" &&
    typeof WebAssembly !== "undefined" &&
    WebAssembly.validate(
      new Uint8Array([
        0, 97, 115, 109, 1, 0, 0, 0, 1, 5, 1, 96, 0, 1, 123, 3, 2, 1, 0, 10, 10, 1, 8, 0, 65, 0,
        253, 15, 253, 98, 11,
      ]),
    )
  );
}

// Average device samples across fractional 16 kHz boundaries, including across callbacks.
export function pcmFrames(sampleRate: number, onFrame: (frame: Float32Array) => void) {
  let frame = new Float32Array(frameSize);
  let offset = 0,
    sum = 0,
    remaining = sampleRate;
  return (samples: Float32Array) => {
    for (const value of samples) {
      let weight = rate;
      while (weight >= remaining) {
        frame[offset++] = (sum + value * remaining) / sampleRate;
        weight -= remaining;
        sum = 0;
        remaining = sampleRate;
        if (offset === frameSize) {
          const ready = frame;
          offset = 0;
          frame = new Float32Array(frameSize);
          onFrame(ready);
        }
      }
      sum += value * weight;
      remaining -= weight;
    }
  };
}

export async function openMicrophone(
  signal: AbortSignal,
  onFrame: (frame: Float32Array) => void,
  onEnded: () => void,
) {
  const context = new AudioContext();
  let stream: MediaStream | undefined;
  let node: AudioNode | undefined;
  const close = () => {
    stream?.getTracks().forEach((track) => track.stop());
    node?.disconnect();
    if (context.state !== "closed") void context.close();
  };
  signal.addEventListener("abort", close, { once: true });
  try {
    await context.resume();
    signal.throwIfAborted();
    const request = navigator.mediaDevices.getUserMedia({
      audio: {
        channelCount: 1,
        echoCancellation: false,
        noiseSuppression: false,
        autoGainControl: false,
      },
    });
    stream = await request;
    signal.throwIfAborted();
    const track = stream.getAudioTracks()[0];
    track.addEventListener("ended", onEnded, { signal });
    const source = context.createMediaStreamSource(stream);
    const samples = pcmFrames(context.sampleRate, onFrame);
    if (context.audioWorklet && typeof AudioWorkletNode !== "undefined") {
      try {
        await context.audioWorklet.addModule(workletUrl);
        signal.throwIfAborted();
        const worklet = new AudioWorkletNode(context, "pontia-pcm");
        worklet.port.onmessage = (event) => samples(event.data);
        node = worklet;
      } catch (error) {
        if (signal.aborted || !context.createScriptProcessor) throw error;
      }
    }
    if (!node) {
      const processor = context.createScriptProcessor(2048, 1, 1);
      processor.onaudioprocess = (event) => samples(event.inputBuffer.getChannelData(0));
      node = processor;
    }
    source.connect(node);
    node.connect(context.destination);
    return track.label;
  } catch (error) {
    close();
    throw error;
  }
}
