import type { APIRoute } from 'astro';
import { agents, developers, url } from '../site';

export const GET: APIRoute = ({ site }) => {
  const locations = [url(), ...agents.map((agent) => url(agent)), developers];
  const xml = locations
    .map((path) => '<url><loc>' + new URL(path, site).href + '</loc></url>')
    .join('');
  return new Response(
    '<?xml version="1.0" encoding="UTF-8"?><urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">' +
      xml +
      '</urlset>',
    { headers: { 'Content-Type': 'application/xml' } },
  );
};
