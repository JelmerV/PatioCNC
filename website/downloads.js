if (location.hash === '#install') document.querySelector('#install').open = true;

const api = 'https://api.github.com/repos/JelmerV/PatioCNC/releases';

async function latestRelease() {
  const response = await fetch(api + '/latest');
  if (response.ok) return response.json();
  // GitHub excludes prereleases from /latest. Before the first stable
  // release, offer the newest public preview and label it explicitly.
  if (response.status !== 404) return;
  const previews = await fetch(api);
  if (!previews.ok) return;
  return (await previews.json()).find(r => !r.draft && r.prerelease);
}

function desktop() {
  const ua = navigator.userAgent;
  if (/Android|Mobile|iPhone|iPad|CrOS/i.test(ua) ||
      (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1)) return;
  if (/Windows NT/.test(ua)) return 'Windows';
  if (/Macintosh/.test(ua)) return 'macOS';
  if (/Linux x86_64/.test(ua)) return 'Linux';
}

function showDownloads(release) {
  if (!release || release.draft) return;
  const version = release.tag_name.replace(/^v/, '');
  const formats = [
    ['Windows', 'Windows x64 installer', `PatioCNC-${version}-windows-x86_64.msi`],
    ['macOS', 'Mac (Intel and Apple silicon)', `PatioCNC-${version}-macos.dmg`],
    ['Linux', 'Linux x64 AppImage', `patiocnc-${version}-x86_64.AppImage`],
    ['Portable', 'Windows x64 portable ZIP', `PatioCNC-${version}-windows-x86_64.zip`],
  ];
  const button = document.querySelector('#download');
  const list = document.querySelector('#install ul');
  const platform = desktop();
  let recommended = false;
  for (const [os, label, name] of formats) {
    const asset = release.assets.find(a => a.name === name && a.state === 'uploaded');
    if (!asset) continue;
    const link = document.createElement('a');
    link.href = asset.browser_download_url;
    const size = (asset.size / 1e6).toFixed(1) + ' MB';
    link.textContent = `${label} · ${size}`;
    const item = document.createElement('li');
    item.append(link);
    list.append(item);
    if (os === platform) {
      recommended = true;
      button.href = link.href;
      button.textContent = 'Download for ' + (os === 'Linux' ? 'Linux x64' : os);
      document.querySelector('#size').textContent = size + ' · ';
    }
  }
  if (!list.childElementCount) return;
  const notes = document.querySelector('#notes');
  notes.href = release.html_url;
  notes.textContent = release.tag_name + (release.prerelease ? ' prerelease' : '') + ' · What’s new';
  if (!recommended) {
    button.textContent = 'Choose a download';
    button.href = '#install';
    document.querySelector('#install').open = true;
    button.addEventListener('click', () => document.querySelector('#install').open = true);
  }
}

// The static links still work when GitHub is unavailable or rate-limited.
latestRelease().then(showDownloads).catch(() => {});
