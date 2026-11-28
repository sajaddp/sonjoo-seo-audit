import type { APIRoute } from 'astro';
import { documentMarkdown, markdownResponse, publishedDocs } from '../lib/docs';

export async function getStaticPaths() {
  return (await publishedDocs()).map((doc) => ({
    params: { slug: doc.slug || 'index' },
    props: { doc },
  }));
}

export const GET: APIRoute = ({ props }) => markdownResponse(documentMarkdown(props.doc));
