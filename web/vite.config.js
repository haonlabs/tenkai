import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'

// Project Pages site is published at https://haonlabs.github.io/tenkai/.
export default defineConfig({
  plugins: [react()],
  base: '/tenkai/',
})
