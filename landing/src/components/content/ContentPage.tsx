import type { ReactNode } from 'react';
import { useHead } from '@unhead/react';

import { usePageMeta } from '@/lib/page-meta';

/**
 * Plain, text-first page for facts that people and answer engines look up:
 * features, pricing, buyer questions, comparisons. Everything is in the
 * prerendered HTML; nothing needs JavaScript to read.
 */
export function ContentPage({
  title,
  heading,
  description,
  path,
  lastUpdated,
  jsonLd,
  children,
}: {
  /** Page name for the "<Page> — Troupe" title. */
  title: string;
  /** The h1. Defaults to the title. */
  heading?: string;
  description: string;
  /** Path with a trailing slash, as in public/sitemap.xml. */
  path: string;
  lastUpdated: string;
  /** Structured data for this page (schema.org), written as JSON-LD. */
  jsonLd?: Record<string, unknown>;
  children: ReactNode;
}) {
  usePageMeta({ title: `${title} — Troupe`, description, path });
  useHead({
    script: jsonLd ? [{ type: 'application/ld+json', innerHTML: JSON.stringify(jsonLd) }] : [],
  });

  return (
    <main id="main-content" className="px-6 pb-24 pt-32">
      <article className="mx-auto max-w-3xl text-[15px] leading-relaxed text-muted-foreground md:text-base">
        <h1 className="text-4xl font-semibold tracking-tight text-foreground">{heading ?? title}</h1>
        <p className="mt-4 text-foreground/90">{description}</p>
        <p className="mt-3 text-sm">Last updated: {lastUpdated}</p>
        <div className="mt-10 grid gap-12">{children}</div>
      </article>
    </main>
  );
}

export function ContentSection({ id, title, children }: { id?: string; title: string; children: ReactNode }) {
  return (
    <section id={id} className="grid scroll-mt-24 gap-3">
      <h2 className="text-xl font-semibold text-foreground">{title}</h2>
      {children}
    </section>
  );
}

export function ContentList({ children }: { children: ReactNode }) {
  return <ul className="grid list-disc gap-2 pl-5">{children}</ul>;
}

export function ContentLink({ href, children }: { href: string; children: ReactNode }) {
  const external = /^https?:\/\//.test(href);
  return (
    <a
      href={href}
      {...(external ? { target: '_blank', rel: 'noreferrer' } : {})}
      className="text-foreground underline underline-offset-4 hover:text-white"
    >
      {children}
    </a>
  );
}

/** A wide table that scrolls sideways on a phone. The wrapper takes focus so
 * keyboard users can scroll it too. */
export function ContentTable({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div role="region" aria-label={label} tabIndex={0} className="overflow-x-auto rounded-lg border border-border focus-ring">
      <table className="w-full min-w-[640px] border-collapse text-left text-sm [&_td]:border-t [&_td]:border-border [&_td]:px-3 [&_td]:py-2.5 [&_td]:align-top [&_th]:px-3 [&_th]:py-2.5 [&_th]:font-medium [&_th]:text-foreground [&_thead_th]:bg-card">
        {children}
      </table>
    </div>
  );
}
