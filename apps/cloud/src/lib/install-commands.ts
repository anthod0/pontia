export const installCommands = {
  npx: "npx @pontia/cli init",
  curl: 'curl -fsSL https://get.pontia.dev/install.sh | sh\n"$HOME/.local/bin/pontia" init',
  bunx: "bunx --bun -p @pontia/cli pontia-install init",
  pnpm: "pnpm dlx @pontia/cli init",
};
