import { ContentLink, ContentPage } from '../components/content/ContentPage';
import { BUYER_QUESTIONS } from '../data/buyer-questions';
import { CONTENT_LAST_UPDATED } from '../lib/content';

export function FaqPage() {
  return (
    <ContentPage
      title="FAQ"
      heading="Troupe questions and answers"
      description="Answers to the questions people ask before they use Troupe: price, agents, platforms, phone access, servers, privacy and how it compares."
      path="/faq/"
      lastUpdated={CONTENT_LAST_UPDATED}
      jsonLd={{
        '@context': 'https://schema.org',
        '@type': 'FAQPage',
        mainEntity: BUYER_QUESTIONS.map((item) => ({
          '@type': 'Question',
          name: item.question,
          acceptedAnswer: { '@type': 'Answer', text: item.answer },
        })),
      }}
    >
      {BUYER_QUESTIONS.map((item) => (
        <section key={item.id} id={item.id} className="grid scroll-mt-24 gap-2">
          <h2 className="text-xl font-semibold text-foreground">{item.question}</h2>
          <p>{item.answer}</p>
          {item.links && (
            <p className="text-sm">
              See{' '}
              {item.links.map((link, index) => (
                <span key={link.href}>
                  {index > 0 && ', '}
                  <ContentLink href={link.href}>{link.label}</ContentLink>
                </span>
              ))}
              .
            </p>
          )}
        </section>
      ))}
    </ContentPage>
  );
}
