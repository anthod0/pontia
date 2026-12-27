declare class AudioWorkletProcessor {
  port: MessagePort;
}
declare function registerProcessor(name: string, processor: typeof AudioWorkletProcessor): void;

class PcmProcessor extends AudioWorkletProcessor {
  process(inputs: Float32Array[][]) {
    const samples = inputs[0]?.[0];
    if (samples) this.port.postMessage(samples);
    return true;
  }
}
registerProcessor("pontia-pcm", PcmProcessor);
export {};
