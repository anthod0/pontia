import { Recognition, type VoiceCommand } from "./recognition";

let recognition: Recognition;
let pending = Promise.resolve();
self.onmessage = ({ data }: MessageEvent<VoiceCommand>) => {
  // Process frames and stop in order across asynchronous cache reads.
  pending = pending
    .then(() => {
      switch (data.type) {
        case "start":
          recognition = new Recognition(data.language, data.locale, (result) =>
            self.postMessage(result),
          );
          return recognition.start();
        case "audio":
          return recognition.audio(data.frame, data.voiced);
        case "stop":
          return recognition.stop();
      }
    })
    .catch((error) => {
      self.postMessage({ type: "error", message: String(error) });
      self.close();
    });
};
