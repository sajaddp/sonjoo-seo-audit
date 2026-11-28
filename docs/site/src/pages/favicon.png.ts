import type { APIRoute } from 'astro';
import pngDataUrl from '../../../../ui/images/sonjoo-mark.png?inline';

export const GET: APIRoute = () => {
  const png = Buffer.from(pngDataUrl.slice(pngDataUrl.indexOf(',') + 1), 'base64');
  return new Response(png, { headers: { 'Content-Type': 'image/png' } });
};
