import {
  LegalLink,
  LegalList,
  LegalPage,
  LegalSection,
  LegalSubsection,
} from '../components/legal/LegalPage';
import { PRIVACY_LAST_UPDATED } from '../lib/legal';
import { DOCS, GITHUB_REPO_URL, ISSUES_URL } from '../lib/links';

const inlineLinkClass = 'text-foreground underline underline-offset-4 hover:text-white';

export function PrivacyPage() {
  return (
    <LegalPage
      title="Privacy"
      description="What the Troupe app sends, what it never sends and how to turn it off, and what the Troupe website collects and loads."
      path="/privacy/"
      lastUpdated={PRIVACY_LAST_UPDATED}
    >
      <LegalSection title="Summary">
        <p>
          Troupe is a free, open-source desktop app. From its first start, the
          app sends an anonymous daily ping. After it has shown you a notice
          once, it also sends usage stats tied to a random install ID. Both are
          on by default. Error reports are sent only if you turn them on. The
          ping and usage stats never contain your code, prompts or file paths.
          This website (usetroupe.dev) counts page views and download clicks.
          Our own counter uses no cookies. The website also loads Google Tag
          Manager, which runs Google Analytics and sets cookies. It may load
          Cloudflare Web Analytics, and it stores testimonial submissions.
          Details below.
        </p>
        <p lang="id">
          <em>Ringkasan:</em> sejak pertama kali dijalankan, aplikasi Troupe
          mengirim ping anonim harian. Setelah menampilkan pemberitahuan satu
          kali, aplikasi juga mengirim statistik pemakaian yang terikat pada ID
          instalasi acak. Keduanya nyala secara default. Laporan error hanya
          dikirim jika Anda menyalakannya. Ping dan statistik pemakaian tidak
          pernah berisi kode, prompt, atau path file Anda. Situs ini menghitung
          kunjungan halaman dan klik unduhan. Penghitung kami sendiri tidak
          memakai cookie. Situs ini juga memuat Google Tag Manager, yang
          menjalankan Google Analytics dan memasang cookie. Situs ini mungkin
          memuat Cloudflare Web Analytics, dan menyimpan testimoni yang dikirim
          lewat formulir. Lihat{' '}
          <a href="#apa-yang-kami-kumpulkan" className={inlineLinkClass}>
            Apa yang kami kumpulkan
          </a>
          .
        </p>
      </LegalSection>

      <LegalSection title="What we collect" id="what-we-collect">
        <p>
          The desktop app and troupe-server send telemetry. The browser and
          phone clients do not send anything to us themselves. They report
          errors, and how long a chat takes to open, to the server that they
          connect to. That server applies its own settings and decides what to
          send. Telemetry is new: builds made before it arrived send nothing,
          and the changelog names the first version that sends it.
        </p>
        <LegalSubsection title="Three tiers">
          <LegalList>
            <li>
              <strong>Anonymous ping</strong> (on by default, from the first
              start). Once a day, Troupe sends its version, operating system,
              processor type, release channel (stable or nightly) and whether it is the
              desktop app or troupe-server. Each ping uses a new random ID, so
              two pings from the same computer cannot be linked.
            </li>
            <li>
              <strong>Usage stats</strong> (on by default, after a one-time
              notice). Which features you use, for example starting a chat and
              which agent you picked, how long the app takes to start and a chat
              takes to open, on which version and operating system, whether
              error reports are on, the days you use it, and where you heard
              about Troupe if you answer that question during setup. For each
              day, how many turns and tokens each agent and model used. These events
              carry a random install ID that Troupe makes on your computer, and
              you can reset it. If the computer is linked to Troupe Connect, one
              event ties the install ID to a keyed hash of your Connect account.
              Troupe sends nothing from this tier until it has shown you the
              notice.
            </li>
            <li>
              <strong>Error reports</strong> (off until you turn them on).
              Crashes, app errors (including errors in the app window), agent
              failures, and failed saves or updates. They carry the install
              ID, so a report can be linked to your usage stats.
            </li>
          </LegalList>
        </LegalSubsection>
        <LegalSubsection title="If you use Troupe Connect">
          <p>
            Troupe Connect makes the hash from your GitHub user ID with a
            secret key. The hash contains no user name, user ID or email
            address, but the Troupe project holds the key and can work out
            which account a hash belongs to. The Connect service also sends
            its own events with that hash when you first sign in, link a
            computer, or open a computer through its relay. The telemetry
            switches in the app and in troupe-server do not turn those off. The
            country on those events can be the location of the Connect service
            instead of yours.
          </p>
        </LegalSubsection>
        <LegalSubsection title="Where it goes">
          <p>
            Troupe sends events to <code>t.usetroupe.dev</code>, a small
            service that the Troupe project runs on Cloudflare. That service
            removes your IP address, adds your country, and passes the events
            to PostHog in the EU (PostHog Cloud EU). Only the country is kept,
            not your IP address or your city. Cloudflare sees your IP address
            to deliver the request, as it does for any website; the service
            does not pass it on. PostHog keeps events for 12 months, then
            deletes them.
          </p>
        </LegalSubsection>
        <LegalSubsection title="What the ping and usage stats never contain">
          <p>
            The anonymous ping and usage stats never contain your code or file
            contents, prompts, agent replies, terminal output, file paths,
            folder names, repository names, host names, IP addresses, email
            addresses, user names, access tokens, passwords or API keys.
          </p>
        </LegalSubsection>
        <LegalSubsection title="What an error report contains">
          <p>
            An error report contains an error message and a stack trace. It
            also names the version that failed, its operating system, and
            whether it is the desktop app or troupe-server. Before a report leaves your computer, Troupe replaces your home
            folder, project paths, email addresses and tokens with
            placeholders, but a message can still contain text that Troupe
            does not recognise, such as a name, a key in an unknown format,
            or part of a file.
          </p>
          <p>
            When Troupe crashes on Linux or macOS, the report also contains
            Troupe&apos;s build ID and memory addresses, so that we can find
            the line of code that failed. The build ID is the same for everyone
            who runs that build. The addresses change each time Troupe starts.
          </p>
        </LegalSubsection>
        <LegalSubsection title="How to turn it off">
          <LegalList>
            <li>
              <strong>In the app:</strong> open Settings and select Privacy.
              Each tier has its own switch: the anonymous ping, Share usage
              stats, and Send error reports.
            </li>
            <li>
              <strong>With an environment variable:</strong> set{' '}
              <code>DO_NOT_TRACK=1</code> or <code>TROUPE_TELEMETRY=off</code>{' '}
              to turn off all three tiers. Troupe also sends nothing when it
              runs in CI.
            </li>
            <li>
              <strong>On troupe-server:</strong> the setup page and{' '}
              <code>troupe-server onboard</code> ask about usage stats and
              error reports. To turn everything off, set{' '}
              <code>{'"telemetry": { "enabled": false }'}</code> in{' '}
              <code>server-config.json</code>.
            </li>
          </LegalList>
          <p>
            The full event list is on the docs page{' '}
            <a href={DOCS.telemetry} className={inlineLinkClass}>
              What Troupe sends
            </a>
            . If an event is not on that list, Troupe does not send it.
          </p>
        </LegalSubsection>
        <LegalSubsection title="Delete your data">
          <p>
            <strong>Reset ID</strong> in Settings &gt; Privacy stops new events
            linking to your old install ID. If you then link the computer to
            Troupe Connect again, the old and the new ID can be tied together
            through your Connect account. To have events under an old install
            ID or your Connect account deleted, open an issue at{' '}
            <LegalLink href={ISSUES_URL}>{ISSUES_URL.replace('https://', '')}</LegalLink>{' '}
            and ask to be contacted privately. A maintainer then deletes them
            in PostHog.
          </p>
        </LegalSubsection>
      </LegalSection>

      <LegalSection
        title="Apa yang kami kumpulkan"
        id="apa-yang-kami-kumpulkan"
        lang="id"
      >
        <p>
          Aplikasi desktop dan troupe-server mengirim telemetri. Klien browser
          dan ponsel tidak mengirim apa pun langsung kepada kami. Keduanya
          melaporkan error, dan waktu yang dibutuhkan chat untuk terbuka, ke
          server yang mereka hubungi. Server itu memakai pengaturannya sendiri
          dan menentukan apa yang dikirim. Telemetri ini baru: build yang
          dibuat sebelumnya tidak mengirim apa pun, dan changelog menyebut
          versi pertama yang mengirimnya.
        </p>
        <LegalSubsection title="Tiga tingkat">
          <LegalList>
            <li>
              <strong>Ping anonim</strong> (nyala secara default, sejak
              pertama kali dijalankan). Sekali sehari, Troupe mengirim versinya,
              sistem operasi, jenis prosesor, kanal rilis (stable atau nightly), dan apakah ini aplikasi
              desktop atau troupe-server. Setiap ping memakai ID acak baru,
              sehingga dua ping dari komputer yang sama tidak bisa
              dihubungkan.
            </li>
            <li>
              <strong>Statistik pemakaian</strong> (nyala secara default,
              setelah pemberitahuan satu kali). Fitur yang Anda pakai,
              misalnya memulai chat dan agen yang Anda pilih, waktu yang
              dibutuhkan aplikasi untuk mulai dan chat untuk terbuka, versi dan
              sistem operasinya, apakah laporan error nyala, hari Anda
              memakainya, dan dari mana Anda mengenal Troupe jika Anda menjawab
              pertanyaan itu saat penyiapan. Untuk setiap hari, jumlah giliran
              dan token yang dipakai setiap agen dan model. Peristiwa ini
              membawa ID instalasi acak yang dibuat Troupe di komputer Anda, dan
              Anda bisa meresetnya. Jika komputer tertaut ke Troupe Connect, satu
              peristiwa menghubungkan ID instalasi dengan hash berkunci dari
              akun Connect Anda. Troupe tidak mengirim apa pun dari tingkat
              ini sebelum menampilkan pemberitahuan.
            </li>
            <li>
              <strong>Laporan error</strong> (mati sampai Anda menyalakannya).
              Crash, error aplikasi (termasuk error di jendela aplikasi),
              kegagalan agen, serta kegagalan menyimpan atau memperbarui.
              Laporan ini membawa ID instalasi, sehingga bisa dihubungkan
              dengan statistik pemakaian Anda.
            </li>
          </LegalList>
        </LegalSubsection>
        <LegalSubsection title="Jika Anda memakai Troupe Connect">
          <p>
            Troupe Connect membuat hash itu dari ID pengguna GitHub Anda
            dengan kunci rahasia. Hash tidak berisi nama pengguna, ID
            pengguna, atau alamat email, tetapi proyek Troupe memegang
            kuncinya dan bisa mengetahui hash itu milik akun mana. Layanan
            Connect juga mengirim peristiwanya sendiri dengan hash itu saat
            Anda pertama kali masuk, menautkan komputer, atau membuka komputer
            lewat relay. Saklar telemetri di aplikasi dan di troupe-server
            tidak mematikan peristiwa tersebut. Negara pada peristiwa itu bisa
            berupa lokasi layanan Connect, bukan negara Anda.
          </p>
        </LegalSubsection>
        <LegalSubsection title="Ke mana data dikirim">
          <p>
            Troupe mengirim peristiwa ke <code>t.usetroupe.dev</code>, layanan
            kecil milik proyek Troupe di Cloudflare. Layanan itu menghapus
            alamat IP Anda, menambahkan negara Anda, lalu meneruskan peristiwa
            ke PostHog di Uni Eropa (PostHog Cloud EU). Hanya negara yang
            disimpan, bukan alamat IP atau kota Anda. Cloudflare melihat
            alamat IP Anda untuk mengantar permintaan, seperti pada situs web
            mana pun; layanan ini tidak meneruskannya. PostHog menyimpan
            peristiwa selama 12 bulan, lalu menghapusnya.
          </p>
        </LegalSubsection>
        <LegalSubsection title="Yang tidak pernah ada di ping dan statistik pemakaian">
          <p>
            Ping anonim dan statistik pemakaian tidak pernah berisi kode atau
            isi file, prompt, balasan agen, output terminal, path file, nama
            folder, nama repositori, nama host, alamat IP, alamat email, nama
            pengguna, token akses, kata sandi, atau API key Anda.
          </p>
        </LegalSubsection>
        <LegalSubsection title="Isi laporan error">
          <p>
            Laporan error berisi pesan error dan stack trace. Laporan juga
            menyebut versi yang gagal, sistem operasinya, dan apakah itu
            aplikasi desktop atau troupe-server. Sebelum laporan
            meninggalkan komputer Anda, Troupe mengganti folder home, path
            proyek, alamat email, dan token dengan placeholder, tetapi pesan
            error masih bisa memuat teks yang tidak dikenali Troupe, misalnya
            nama, kunci dengan format yang tidak dikenal, atau potongan file.
          </p>
          <p>
            Saat Troupe crash di Linux atau macOS, laporan juga berisi build ID
            Troupe dan alamat memori, supaya kami bisa menemukan baris kode yang
            gagal. Build ID sama untuk semua orang yang memakai build itu.
            Alamat memori berubah setiap kali Troupe dijalankan.
          </p>
        </LegalSubsection>
        <LegalSubsection title="Cara mematikannya">
          <LegalList>
            <li>
              <strong>Di aplikasi:</strong> buka Settings, lalu pilih Privacy.
              Setiap tingkat punya saklar sendiri: ping anonim, Share usage
              stats, dan Send error reports.
            </li>
            <li>
              <strong>Dengan variabel lingkungan:</strong> atur{' '}
              <code>DO_NOT_TRACK=1</code> atau <code>TROUPE_TELEMETRY=off</code>{' '}
              untuk mematikan ketiga tingkat. Troupe juga tidak mengirim apa
              pun saat berjalan di CI.
            </li>
            <li>
              <strong>Di troupe-server:</strong> halaman setup dan{' '}
              <code>troupe-server onboard</code> menanyakan statistik
              pemakaian dan laporan error. Untuk mematikan semuanya, atur{' '}
              <code>{'"telemetry": { "enabled": false }'}</code> di{' '}
              <code>server-config.json</code>.
            </li>
          </LegalList>
          <p>
            Daftar lengkap peristiwa ada di halaman dokumentasi{' '}
            <a href={DOCS.telemetry} className={inlineLinkClass}>
              What Troupe sends
            </a>
            . Peristiwa yang tidak ada di daftar itu tidak dikirim Troupe.
          </p>
        </LegalSubsection>
        <LegalSubsection title="Menghapus data Anda">
          <p>
            <strong>Reset ID</strong> di Settings &gt; Privacy membuat
            peristiwa baru tidak lagi terhubung ke ID instalasi lama Anda.
            Jika setelah itu Anda menautkan komputer ke Troupe Connect lagi,
            ID lama dan ID baru bisa dihubungkan lewat akun Connect Anda.
            Untuk meminta penghapusan peristiwa di bawah ID instalasi lama
            atau akun Connect Anda, buka issue di{' '}
            <LegalLink href={ISSUES_URL}>{ISSUES_URL.replace('https://', '')}</LegalLink>{' '}
            dan minta dihubungi secara pribadi. Maintainer lalu menghapusnya
            di PostHog.
          </p>
        </LegalSubsection>
      </LegalSection>

      <LegalSection title="Website: analytics and third-party requests">
        <LegalList>
          <li>
            <strong>Page views and download clicks</strong>: each page you
            open, except the docs, sends <code>landing_viewed</code> to
            t.usetroupe.dev. Each link to an app download that you click sends{' '}
            <code>download_clicked</code>; links to the releases page do not.
            The service forwards them to PostHog in the EU (PostHog Cloud EU). An
            event holds the page name, the operating system and release channel
            of the download you clicked, and the <code>utm_source</code> and{' '}
            <code>utm_campaign</code> of the link you followed. The service adds
            your country. It uses your IP address only for that and to limit
            requests, and does not pass it on. The site sets no cookie and
            writes nothing to browser storage for this. Each page load gets a
            new random ID that is kept only in memory. Nothing is sent when your
            browser has Global Privacy Control or Do Not Track turned on.
          </li>
          <li>
            <strong>Google Tag Manager</strong> (container{' '}
            <code>GTM-M7G7GR3C</code>) is loaded on every page. When we last
            checked, on 22 December 2026, it ran Google Analytics 4, which
            sends page views to Google and sets the cookies <code>_ga</code>{' '}
            and <code>_ga_*</code> for 400 days. It does this also when your
            browser has Global Privacy Control or Do Not Track turned on. The
            tags are configured inside that container, which is not visible in
            this repository.
          </li>
          <li>
            <strong>Cloudflare Web Analytics</strong>: the Content Security
            Policy allows the Cloudflare Insights script and endpoint. Whether
            it is turned on for usetroupe.dev is a dashboard setting we have not
            verified.
          </li>
          <li>
            <strong>Fonts</strong> (Inter and Paper Mono) are served from
            usetroupe.dev. The site does not load fonts from Google.
          </li>
          <li>
            <strong>Images</strong> for testimonials may be loaded from the
            address the author gave, for example GitHub or unavatar.io. When a
            testimonial has no image, the page shows the author&apos;s
            initials. No other third-party images or videos are loaded.
          </li>
          <li>
            The homepage asks <code>/api/releases</code> on usetroupe.dev for
            the latest Troupe versions. That endpoint reads the public GitHub
            releases; your browser does not contact GitHub for it.
          </li>
          <li>
            The site sets the <code>Referrer-Policy: no-referrer</code>{' '}
            header.
          </li>
          <li>
            The site does not currently show a cookie consent banner.
          </li>
        </LegalList>
      </LegalSection>

      <LegalSection title="Website: testimonial form">
        <p>If you submit a testimonial at /testimonial/submit, we store:</p>
        <LegalList>
          <li>Your quote, name, and role, as you typed them.</li>
          <li>
            An avatar: either an uploaded image (PNG, JPEG, GIF, or WebP, up to
            2 MB) stored in a Cloudflare R2 bucket, or an avatar URL you
            provide.
          </li>
          <li>The submission time and a moderation status (pending, approved, or rejected).</li>
        </LegalList>
        <p>
          Data is stored in Cloudflare D1 (database) and R2 (uploaded avatars).
          Submissions are reviewed before they appear publicly; pending and
          rejected ones are only visible to the maintainer through a
          token-protected moderation page.
        </p>
        <p>
          To limit spam, the form handler hashes your IP address with SHA-256
          and keeps the hash with a timestamp in a rate-limit table (limit: 5
          submissions per hour). Rows older than one hour are deleted when a
          new submission is checked. The raw IP address is not stored by this
          code. When a secret salt is configured on the server, it is
          combined with the IP address before hashing; without it, the hash
          is unsalted. We did not verify whether the production site has the
          salt configured.
        </p>
      </LegalSection>

      <LegalSection title="Hosting">
        <p>
          The site and its API appear to be built for Cloudflare Pages
          (Pages Functions, D1, R2). Cloudflare, as host, may process
          request logs such as IP addresses under its own policy. We did not
          verify the production hosting configuration beyond the repository.
        </p>
      </LegalSection>

      <LegalSection title="Desktop app and troupe-server">
        <LegalList>
          <li>
            Telemetry is described in{' '}
            <a href="#what-we-collect" className={inlineLinkClass}>
              What we collect
            </a>{' '}
            above. The source is public at{' '}
            <LegalLink href={GITHUB_REPO_URL}>github.com/gnoviawan/troupe</LegalLink>.
          </li>
          <li>
            The app includes the Tauri updater, configured to read{' '}
            <code>latest.json</code> from the project&apos;s GitHub releases.
            Checking for updates therefore contacts GitHub. The app also reads
            release notes from api.github.com. Exactly when automatic checks
            run was not verified.
          </li>
          <li>
            Your terminals, files, and projects stay on your machine. If you
            use features that connect elsewhere (AI coding agents, MCP
            servers, SSH, a browser pane, or troupe-server), the data you send
            goes to the service you chose, under that service&apos;s own
            policy. We did not audit each of these integrations for this page.
          </li>
        </LegalList>
      </LegalSection>

      <LegalSection title="Removal and questions">
        <p>
          To ask for your testimonial or telemetry under an old install ID
          or your Connect account to be removed, or to ask any privacy question, open an issue at{' '}
          <LegalLink href={ISSUES_URL}>{ISSUES_URL.replace('https://', '')}</LegalLink>.
          Please do not post private information in a public issue; say that
          you want to be contacted privately and a maintainer will reply on
          the issue. There is no dedicated privacy email address.
        </p>
      </LegalSection>

      <LegalSection title="Changes">
        <p>
          This page lives in the open-source repository. Changes are made by
          pull request and the date above is updated.
        </p>
      </LegalSection>
    </LegalPage>
  );
}
