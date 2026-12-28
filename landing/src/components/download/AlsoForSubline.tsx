import { DESKTOP_OS, otherDesktopOs, osLabel, type DesktopOs, type Os } from '@/lib/platform';
import { trackDownload } from '@/lib/site-telemetry';
import { cn } from '@/lib/utils';
import { useDownload } from './DownloadContext';

const LINK_CLASS =
  'inline-flex min-h-11 items-center rounded-sm text-foreground underline underline-offset-4 outline-hidden focus-ring md:min-h-0';

function OsDownloadLink({ os }: { os: DesktopOs }) {
  const { stableUrlForOs } = useDownload();
  return (
    <a href={stableUrlForOs(os)} className={LINK_CLASS} onClick={() => trackDownload(os, 'stable')}>
      {osLabel(os)}
    </a>
  );
}

function AlsoForNames({ first, second }: { first: DesktopOs; second: DesktopOs }) {
  return (
    <>
      Also for <OsDownloadLink os={first} /> and <OsDownloadLink os={second} />
    </>
  );
}

function AlsoForAll() {
  const [mac, windows, linux] = DESKTOP_OS;
  return (
    <>
      Also for <OsDownloadLink os={mac} />, <OsDownloadLink os={windows} /> and <OsDownloadLink os={linux} />
    </>
  );
}

/**
 * "Also for …" under a download control.
 * - Desktop (from 768px): follows html[data-os]. On Windows: "Also for macOS
 *   and Linux". Each name links to that OS's stable file.
 * - Phone (below 768px), and the phone sheet: lists all three systems.
 * Both desktop variants and the phone line render; CSS shows one, so the
 * prerendered HTML and hydration match.
 */
export function AlsoForSubline({
  className,
  variant = 'hero',
}: {
  className?: string;
  /** Hero: OS-aware on desktop, all three on a phone. Sheet: all three. */
  variant?: 'hero' | 'sheet';
}) {
  if (variant === 'sheet') {
    return (
      <span className={cn('text-sm leading-5 text-muted-foreground', className)}>
        <AlsoForAll />
      </span>
    );
  }

  const desktopLines: Array<{ os: Os; first: DesktopOs; second: DesktopOs }> = (
    ['mac', 'windows', 'linux'] as const
  ).map((os) => {
    const [first, second] = otherDesktopOs(os);
    return { os, first, second };
  });

  return (
    <div className={cn('hero-in text-center text-sm leading-5 text-muted-foreground [--n:2] md:text-left md:text-[13px]', className)}>
      <p className="hidden md:block" data-download-subline="desktop">
        {desktopLines.map(({ os, first, second }) => (
          <span key={os} data-os-item={os}>
            <AlsoForNames first={first} second={second} />
          </span>
        ))}
        <span> · Free and open source, MIT</span>
      </p>
      <p className="md:hidden" data-download-subline="phone">
        <AlsoForAll />
        <br />
        Free and open source, MIT
      </p>
    </div>
  );
}
