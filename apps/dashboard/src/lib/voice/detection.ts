import { packFor } from "./models";
import type { Prediction } from "./tinyasr";

const stages = [
  [1, 0.85],
  [2, 0.75],
  [5, 0.6],
  [10, 0.6],
  [20, 0.6],
];
export const rate = 16000;
export const frameSize = 640;

export class Detection {
  private speech = new Float32Array(30 * rate);
  private length = 0;
  private stage = 0;
  private lastVoice = -Infinity;
  private copied = 0;
  private confirmed = false;

  // Keep five 40 ms frames on each side of speech, counting overlapping frames once.
  collect(frames: Float32Array[], voiced: boolean) {
    const index = frames.length - 1;
    if (voiced) this.lastVoice = index;
    if (index - this.lastVoice > 5 || this.length > this.speech.length) return;
    for (let i = Math.max(this.copied, index - 5); i <= index; i++) {
      if (this.length < this.speech.length) this.speech.set(frames[i], this.length);
      this.length += frameSize;
    }
    this.copied = index + 1;
  }

  get done() {
    return this.stage === stages.length && (this.confirmed || this.length > this.speech.length);
  }

  check(predict: (audio: Float32Array) => Prediction[], stop: boolean) {
    let result: Prediction | undefined;
    while (this.stage < stages.length && this.length >= stages[this.stage][0] * rate) {
      const [seconds, threshold] = stages[this.stage++];
      const [best] = predict(this.speech.subarray(0, seconds * rate));
      if (
        best &&
        packFor(best.language) &&
        best.probability >= (this.confirmed ? Math.max(0.8, threshold) : threshold)
      ) {
        result = best;
        this.confirmed = true;
      }
    }
    if (stop && !this.confirmed && this.length >= rate / 2 && this.length <= this.speech.length) {
      const ranked = predict(this.speech.subarray(0, this.length));
      const best = ranked[0];
      if (best?.probability >= 0.6) {
        if (packFor(best.language)) {
          this.confirmed = true;
          result = best;
        }
      } else result = ranked.find((item) => item.probability >= 0.4 && packFor(item.language));
    }
    if (result) return { language: result.language, confirmed: this.confirmed };
  }
}
