import type { RouteObject } from 'react-router';

import { App } from '../App';
import { ComparePage } from './ComparePage';
import { FaqPage } from './FaqPage';
import { FeaturesPage } from './FeaturesPage';
import { HomePage } from './HomePage';
import { NotFoundPage } from './NotFoundPage';
import { PricingPage } from './PricingPage';
import { PrivacyPage } from './PrivacyPage';
import { RouteError } from './RouteError';
import { TermsPage } from './TermsPage';
import { TestimonialListPage } from './TestimonialListPage';
import { TestimonialSubmitPage } from './TestimonialSubmitPage';

export const routes: RouteObject[] = [
  {
    path: '/',
    Component: App,
    children: [
      {
        // A route that throws shows RouteError inside the App layout,
        // instead of React Router's default error screen.
        ErrorBoundary: RouteError,
        children: [
          {
            index: true,
            Component: HomePage,
          },
          {
            path: 'features',
            Component: FeaturesPage,
          },
          {
            path: 'pricing',
            Component: PricingPage,
          },
          {
            path: 'faq',
            Component: FaqPage,
          },
          {
            path: 'compare',
            Component: ComparePage,
          },
          {
            path: 'testimonial/submit',
            Component: TestimonialSubmitPage,
          },
          {
            path: 'testimonial/list',
            Component: TestimonialListPage,
          },
          {
            path: 'privacy',
            Component: PrivacyPage,
          },
          {
            path: 'terms',
            Component: TermsPage,
          },
          {
            path: '*',
            Component: NotFoundPage,
          },
        ],
      },
    ],
  },
];
