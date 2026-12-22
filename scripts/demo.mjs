// Uruchamia aplikację w trybie demo: zamiast klienta League gra wbudowany scenariusz meczu.
// Użycie: npm run demo
import { spawn } from "node:child_process";

const child = spawn("npx", ["tauri", "dev"], {
  stdio: "inherit",
  shell: true,
  env: { ...process.env, DEJAVU_QUEUE_DEMO: "1" },
});
child.on("exit", (code) => process.exit(code ?? 0));
