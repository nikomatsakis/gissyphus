import { defineConfig } from "vite";
import commonjs from "@rollup/plugin-commonjs";
import { resolve } from "path";

export default defineConfig({
  build: {
    outDir: "dist",
    rollupOptions: {
      input: {
        main: resolve(__dirname, "index.html"),
        chat: resolve(__dirname, "chat.html"),
        overview: resolve(__dirname, "overview.html"),
      },
      plugins: [
        commonjs({
          include: [/node_modules/, /mynah-ui/],
          requireReturnsDefault: "auto",
        }),
      ],
    },
  },
  optimizeDeps: {
    include: ["@aws/mynah-ui"],
  },
});
