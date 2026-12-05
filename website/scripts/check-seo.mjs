import { readFile, readdir } from 'node:fs/promises'
import { join, relative, resolve } from 'node:path'
import assert from 'node:assert/strict'

// Fail the build if a public release silently disables discovery again.
const out = resolve(process.argv[2] || 'docs/.vitepress/dist')
const preview = process.env.VERCEL_ENV === 'preview'
const origin = (process.env.SITE_URL || 'https://openscp.fluffycx.cn').replace(/\/$/, '')
const base = process.env.SITE_BASE || '/'
const robots = await readFile(join(out, 'robots.txt'), 'utf8')
if (preview) {
  assert.match(robots, /Disallow: \//)
  assert.match(await readFile(join(out, 'index.html'), 'utf8'), /name="robots" content="noindex, nofollow"/)
  console.log('SEO check: preview indexing disabled')
} else {
  const sitemapUrl = `${origin}${base}sitemap.xml`
  assert.ok(!/Disallow:\s*\//.test(robots), 'Production robots.txt blocks crawling')
  assert.ok(robots.includes(`Sitemap: ${sitemapUrl}`), 'Missing sitemap discovery')
  const sitemap = await readFile(join(out, 'sitemap.xml'), 'utf8')
  assert.match(sitemap, /<urlset\b/)
  const locations = [...sitemap.matchAll(/<loc>([^<]+)<\/loc>/g)].map(match => match[1])
  assert.ok(locations.length > 0, 'Empty sitemap')
  assert.ok(locations.every(url => url.startsWith(`${origin}${base}`) && !url.endsWith('.html') && !url.includes('404')), 'Invalid sitemap URLs')
  assert.match(sitemap, /hreflang="zh-CN"/)
  assert.match(sitemap, /hreflang="en-US"/)
  let count = 0
  async function verify(directory) {
    for (const entry of await readdir(directory, { withFileTypes: true })) {
      const file = join(directory, entry.name)
      if (entry.isDirectory()) { await verify(file); continue }
      if (!entry.name.endsWith('.html') || entry.name === '404.html') continue
      const html = await readFile(file, 'utf8')
      const route = relative(out, file).replaceAll('\\', '/').replace(/index\.html$/, '').replace(/\.html$/, '')
      const canonical = `${origin}${base}${route}`
      assert.ok(!/name="robots" content="[^"]*noindex/.test(html), `noindex: ${route}`)
      assert.ok(html.includes(`rel="canonical" href="${canonical}"`), `canonical: ${route}`)
      assert.ok(locations.includes(canonical), `Not in sitemap: ${canonical}`)
      count++
    }
  }
  await verify(out)
  assert.equal(locations.length, count, 'Sitemap must list every public HTML page exactly once')
  console.log(`SEO check: ${count} indexable pages, canonical URLs and bilingual sitemap verified`)
}
