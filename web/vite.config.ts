import { defineConfig } from "vite";
import commonjs from "@rollup/plugin-commonjs";

export default defineConfig({
  build: {
    outDir: "dist",
    rollupOptions: {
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
