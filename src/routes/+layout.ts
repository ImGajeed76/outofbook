// Static prerender for all routes. The app is fully client-side past first
// paint; localStorage and Lichess API calls only run in the browser.
export const prerender = true;
export const ssr = true;
