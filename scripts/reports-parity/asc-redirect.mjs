// Node's side of the App Store Connect stand-in: its address is not configurable, so fetch is pointed at the fake.
const real = globalThis.fetch;
globalThis.fetch = (url, init) => real(String(url).replace("https://api.appstoreconnect.apple.com", `${process.env.ASC_REDIRECT}/asc`), init);
