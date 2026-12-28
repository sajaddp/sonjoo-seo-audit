import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';

// Only embed emitted client assets. No filesystem access at runtime.
function embed() {
  return {
    name: 'sonjoo-embed',
    enforce: 'post',
    generateBundle(_, bundle) {
      const entries = Object.keys(bundle).sort().map(file => {
        if (!/^[\w.-]+\.(js|css)$/.test(file)) throw new Error('Unexpected asset ' + file);
        const mime = file.endsWith('.js') ? 'JS' : 'CSS';
        return `    "/workbench/${file}" => (include_bytes!("${file}"), ${mime}),`;
      });
      this.emitFile({ type: 'asset', fileName: 'assets.rs',
        source: ['match path {', ...entries, '    _ => return None,', '}', ''].join('\n') });
    }
  };
}

export default defineConfig({
  base: '/workbench/',
  plugins: [svelte(), tailwindcss(), embed()],
  resolve: { dedupe: ['svelte'] },
  build: {
    target: 'es2022',
    cssCodeSplit: false,
    modulePreload: false,
    rolldownOptions: {
      input: Object.fromEntries(['app','live','home','tools','replay'].map(name => [name, '../workbench/' + name + '.js'])),
      preserveEntrySignatures: 'strict',
      external: [/\/locale\.js$/],
      output: {
        paths: id => id.endsWith('/locale.js') ? './locale.js' : id,
        entryFileNames: '[name].js',
        chunkFileNames: '[name].js',
        assetFileNames: 'studio.[ext]'
      }
    }
  }
});
