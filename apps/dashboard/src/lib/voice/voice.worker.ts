import { Recognition, type VoiceCommand } from "./recognition";

let recognition: Recognition;
self.onmessage = ({ data }: MessageEvent<VoiceCommand>) => {
  try {
    switch (data.type) {
      case "start":
        recognition = new Recognition(data.language, data.locale, (result) =>
          self.postMessage(result),
        );
        recognition.start();
        break;
      case "audio":
        recognition.audio(data.frame, data.voiced);
        break;
      case "stop":
        recognition.stop();
        break;
      case "retry":
        recognition = recognition.retry();
        break;
    }
  } catch (error) {
    recognition.fail(error);
  }
};
