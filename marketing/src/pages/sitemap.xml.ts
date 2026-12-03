import type { APIRoute } from "astro";

// One page, so the sitemap is written by hand.
export const GET: APIRoute = ({ site }) =>
  new Response(
    `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"><url><loc>${new URL("/", site).href}</loc></url></urlset>\n`,
    { headers: { "Content-Type": "application/xml" } },
  );
