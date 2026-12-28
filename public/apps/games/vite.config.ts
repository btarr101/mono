import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'

export default defineConfig({
  plugins: [react()],
  // Keep the portal's bundle out of /assets/, which is where the Grappl wasm
  // build loads its own runtime assets from.
  build: {
    assetsDir: 'static',
  },
})
