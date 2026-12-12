import { SettingsManager } from "@earendil-works/pi-coding-agent";

export default async function saveDefaultModel() {
  const settings = SettingsManager.create(process.cwd());
  settings.setDefaultModelAndProvider(
    process.env.PONTIA_PI_PROVIDER!,
    process.env.PONTIA_PI_MODEL!,
  );
  settings.setDefaultThinkingLevel(
    (process.env.PONTIA_PI_EFFORT || undefined) as Parameters<
      typeof settings.setDefaultThinkingLevel
    >[0],
  );
  await settings.flush();
  if (!settings.drainErrors().length) console.log("pontia-model-saved");
}
