import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'

// base './' keeps every asset relative so the build works on a project Pages URL.
export default defineConfig({
  plugins: [react()],
  base: './',
})
