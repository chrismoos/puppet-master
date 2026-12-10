export async function openShare(openWindow, mint, destination) {
  const url = new URL(destination);
  if (url.protocol !== "http:" && url.protocol !== "https:")
    throw Error("Invalid share address");

  const tab = openWindow();
  if (!tab) throw Error("The browser blocked opening a new tab");
  tab.opener = null;
  try {
    const response = await mint();
    if (typeof response?.token !== "string" || !response.token ||
        typeof response.expiresInMs !== "number")
      throw Error("Malformed share token response");
    const fragment = url.hash;
    url.hash = "";
    const separator = url.href.includes("?") ? "&" : "?";
    tab.location.href = `${url.href}${separator}fwd_token=${encodeURIComponent(response.token)}${fragment}`;
  } catch (error) {
    tab.close();
    throw error;
  }
}
