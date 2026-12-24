import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'

const target = process.env.VITE_API_PROXY_TARGET

export default defineConfig({
  plugins: [react()],
  server: {
    proxy: target ? { '/api': { target, changeOrigin: true } } : undefined,
  },
})
