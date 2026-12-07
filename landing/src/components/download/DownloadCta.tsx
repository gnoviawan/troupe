import { Button, type ButtonSize } from '@/components/ui/Button';
import { ChevronIcon, OsIcon } from '@/components/ui/Icons';
import { useLinkedChannel } from '@/lib/linked-channel';
import { DESKTOP_OS, osLabel } from '@/lib/platform';
import { cn } from '@/lib/utils';
import type { ChannelId } from './DownloadContext';
import * as DownloadMenu from './DownloadMenu';
import * as DownloadSheet from './DownloadSheet';

/** Icon + label for every desktop OS. CSS shows the one that matches html[data-os]. */
function OsCtaParts({ prefix, iconSize, labels }: { prefix: string; iconSize: number; labels: boolean }) {
  return (
    <>
      {DESKTOP_OS.map((os) => (
        <OsIcon key={`icon-${os}`} os={os} size={iconSize} className="-mt-0.5" data-os-item={os} />
      ))}
      {labels
        ? DESKTOP_OS.map((os) => (
            <span key={`label-${os}`} data-os-item={os}>
              {`${prefix} ${osLabel(os)}`}
            </span>
          ))
        : null}
    </>
  );
}

/**
 * The page's main download control:
 * - from 768px: "Download for <OS>" opens the Stable / Nightly menu;
 * - below 768px: "Get Troupe for desktop" opens the sheet (a phone cannot run the app).
 * Both render; CSS shows one, so prerendered HTML and hydration match.
 * The desktop OS label and icon are also all rendered; html[data-os] (set in
 * <head> before first paint) shows the matching one, so the label does not
 * flash from macOS to Windows or Linux.
 */
export function DownloadCta({
  size = 'lg',
  className,
  compact = false,
}: {
  size?: ButtonSize;
  className?: string;
  /** Nav version: "Download" only, small. */
  compact?: boolean;
}) {
  // A shared link (`?channel=nightly`, from the sheet's "Send to my computer" or
  // "Copy link") opens the page on that channel. Null until after hydration.
  const linked = useLinkedChannel();
  const prefix = linked === 'nightly' ? 'Download Nightly for' : 'Download for';
  const channels: ChannelId[] = linked === 'nightly' ? ['nightly', 'stable'] : ['stable', 'nightly'];

  return (
    <>
      <div className={cn('hidden md:flex', className)} data-download-cta="desktop">
        <DownloadMenu.Root>
          <DownloadMenu.Trigger
            render={<Button size={compact ? 'sm' : size} className={compact ? 'pr-3.5 pl-3' : undefined} />}
          >
            {compact ? (
              <>
                <span className="sr-only">
                  {DESKTOP_OS.map((os) => (
                    <span key={os} data-os-item={os}>
                      {`${prefix} ${osLabel(os)}`}
                    </span>
                  ))}
                </span>
                <OsCtaParts prefix={prefix} iconSize={14} labels={false} />
                <span aria-hidden="true">Download</span>
              </>
            ) : (
              <>
                <OsCtaParts prefix={prefix} iconSize={16} labels />
                <ChevronIcon
                  size={14}
                  className="-mr-3 -ml-0.5 opacity-85 transition-transform duration-150 ease-(--ease-out) in-aria-expanded:rotate-180 motion-reduce:transition-none"
                />
              </>
            )}
          </DownloadMenu.Trigger>
          <DownloadMenu.Content>
            <DownloadMenu.Group>
              <DownloadMenu.Label />
              {channels.map((id) => (
                <DownloadMenu.Channel key={id} value={id} fromLink={linked === id && id === 'nightly'} />
              ))}
            </DownloadMenu.Group>
            <DownloadMenu.Footer />
          </DownloadMenu.Content>
        </DownloadMenu.Root>
      </div>

      <div className={cn('flex w-full md:hidden', compact && 'w-auto', className)} data-download-cta="phone">
        {/* key: start again on the linked channel once it is known (the sheet is closed then). */}
        <DownloadSheet.Root key={linked ?? 'none'} defaultChannel={linked ?? 'stable'}>
          <DownloadSheet.Trigger render={<Button size={compact ? 'sm' : 'touch'} />}>
            {compact ? 'Get it' : 'Get Troupe for desktop'}
          </DownloadSheet.Trigger>
          <DownloadSheet.Content>
            <DownloadSheet.Header />
            <DownloadSheet.ChannelPicker />
            <DownloadSheet.Actions />
            <DownloadSheet.Footer />
          </DownloadSheet.Content>
        </DownloadSheet.Root>
      </div>
    </>
  );
}
