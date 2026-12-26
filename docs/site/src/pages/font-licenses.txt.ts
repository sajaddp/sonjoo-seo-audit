import type { APIRoute } from 'astro';
import vazirmatn from '../../../../ui/fonts/OFL-Vazirmatn.txt?raw';

export const GET: APIRoute = () => new Response(
  'Vazirmatn\n\n' + vazirmatn.trim() + '\n',
  { headers: { 'Content-Type': 'text/plain; charset=utf-8' } },
);
