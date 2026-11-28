import type { APIRoute } from 'astro';
import dmSans from '../../../../ui/fonts/OFL-DM-Sans.txt?raw';
import bricolage from '../../../../ui/fonts/OFL-Bricolage-Grotesque.txt?raw';

export const GET: APIRoute = () => new Response(
  ['DM Sans', dmSans.trim(), 'Bricolage Grotesque', bricolage.trim()].join('\n\n') + '\n',
  { headers: { 'Content-Type': 'text/plain; charset=utf-8' } },
);
