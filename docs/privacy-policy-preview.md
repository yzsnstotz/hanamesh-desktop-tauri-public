# Privacy Policy

This is the English privacy policy from the HanaMesh website candidate for 0.2.0-rc.268, provided as a public preview for SignPath review.

Effective date: 2026-12-08.

## 1. Scope and responsibility

IDAAS operates HanaMesh. This policy applies to personal information processed by the HanaMesh website, client, and plugins for login, device binding, plugin activity, search analytics, and email subscriptions. The privacy contact email is [privacy@hanamesh.com](mailto:privacy@hanamesh.com).

## 2. Sign-in, wallets and devices

HanaMesh supports GitHub OAuth and wallet-signature sign-in. Account pages show GitHub, email and wallet bindings. Email is used for separate verification, linking and identity signals, not sign-in. The identity service maintains sessions with account cookies and records the relevant account, identity, wallet address and device ownership information.

Device binding associates the current device with your account. Use the link supplied by the client and check the device and account first. Sign-in, device binding and wallet connection are confirmed separately; usage recording in the HanaMesh client is on by default and can be turned off at any time (see section 3). Disconnecting a browser wallet does not remove server-side binding or historical records.

## 3. Plugin activity: what is recorded and when it is uploaded

HanaMesh usage records support usage-points workflows. Collection concerns plugin activity, excluding conversation content, command bodies, tool inputs and outputs, file contents and credentials. The Claude Code/Codex upload notice lists plugin and feature names, call time, success or failure, and channel.

Authorization differs by channel:

- HanaMesh client/DSH: usage recording is on by default once the HanaMesh suite is installed, and the first run shows a one-line notice. The device then registers with the server (sending its public key and device name), and usage events are signed and reported. Recorded fields are plugin and feature names, call time, success or failure, channel, and the token usage numbers of turns related to plugin calls (no content). You can turn it off at any time on the client's Usage page: switch it off, then confirm the withdrawal. Turning it off stops recording and clears the local pending records; the server-side deletion result is checked separately.
- Claude Code/Codex: After the host permits the plugin to run, minimal call metadata is recorded locally. Usage records are not uploaded until you consent on the website and bind your account; runtime downloads and binding setup may connect to the internet. Local activity records are retained on a rolling 30-day window using `backfillWindowDays=30`; expired records are cleared the next time the plugin runs. If the setting is invalid, local records are retained and uploads are paused. Installation deduplication metadata is retained separately.

You can disable HanaMesh in Claude Code/Codex plugin management to stop recording. Disabling is not confirmation that local or server history has been deleted; withdrawal and remote completion require separate checks.

## 4. Plugin search records and cookies

To improve search, we record search terms, results and clicks, including an account identifier and the current browsing-session identifier. Search analytics records do not record IP addresses. Records also include search type, filters and sort order, result count, the first 20 result plugin IDs, click positions and plugin IDs, latency, time and applicable interface language. Agent keyword searches are marked with their source.

Signed-out searches still have an anonymous browsing-session identifier; signed-in searches can be associated with the account. The search session uses an HttpOnly, Secure, SameSite=Lax cookie that expires after 30 minutes without search activity. Search records are automatically deleted after 90 days.

Email addresses and key-like strings are redacted using recognition rules that cannot identify every secret. Do not enter passwords, private keys or sensitive personal information. “Search docs” matches articles in the current language in the browser and does not call the plugin-search endpoint.

“No IP recording” and “90 days” apply only to these search analytics records. They are not site-wide promises for account data, community content, on-chain data or edge-service logs such as Cloudflare logs.

## 5. Newsletter and Resend

To subscribe, you must provide an email address, actively consent, and click the valid confirmation link sent by Resend. After confirmation, you may receive emails about new plugins, new releases, airdrop availability, and version updates. Each subscription email provides a way to unsubscribe.

The subscription feature stores the email address, status, language, subscription source, consent version, and related timestamps in Cloudflare D1. Only token hashes and expiration periods are stored. Confirmation links are single-use and valid for 24 hours; unsubscribe links are valid for 365 days. Resubscribing requires a new confirmation, which invalidates the old unsubscribe link.

Resend receives the sender and recipient email addresses, the subject and body in the selected language, confirmation and unsubscribe links, and the unsubscribe header. For rate limiting, the Worker hashes the connection IP provided by Cloudflare and the email address, then writes them to a D1 counter. Identity email verification and marketing subscriptions are handled separately.

## 6. Cloudflare and other service boundaries

Depending on the features you use, the following service providers may process the corresponding data.

| Service | Data and purpose |
| --- | --- |
| Cloudflare | Provides website hosting, D1, KV, R2, and edge processing; edge services process connection IP addresses and request metadata. When Workers AI embeddings are used, it processes public plugin information and retrieval text. |
| GitHub | OAuth code/token exchange and user identity, repository ownership proofs, and public repository/README retrieval. |
| Resend | Processes email addresses, email content, and related delivery data required to send verification or subscription emails. |
| OpenAI | Provides embedding services and processes public plugin information and retrieval text. Before queries are sent, email addresses and strings resembling secrets are redacted according to the applicable rules. Do not enter sensitive information. |
| Wallet and chain RPC | Your selected wallet handles address reads, sign-in signatures, network changes and transactions you confirm. Configured RPC services handle public chain state and transaction requests; direct browser connections expose connecting IPs to the service. Public on-chain addresses/transactions are not controlled by website deletion mechanisms. |
| Supabase | Provides managed PostgreSQL for storing server-side business data. |

Requests, security, and service logs held by Cloudflare, GitHub, Resend, OpenAI, Supabase, the chain RPC provider configured for the current network, and the wallet provider you choose are retained under each provider’s own policies.

## 7. Retention and personal requests

The table below lists HanaMesh’s retention periods. Automatic cleanup runs according to the schedule of the relevant task.

| Data | Current mechanism and period |
| --- | --- |
| Host search details/clicks/daily totals and query rollups; Semantic query log | All have a 90-day cutoff. Host hourly jobs clean separate phases; Semantic feedback cascades with deleted query logs. Daily query rollups also contain redacted query text and receive the same cleanup. |
| Client/DSH local events | Terminal events with a sent timestamp default to cleanup 90 days after sending, on a subsequent new-event write, configurable. Pending events are not evicted by age. This differs from the Agent’s 30-day window. |
| Server-side usage records | Raw events are retained for 90 days by default, and daily summaries are generated before cleanup. Summaries without an automatic expiration, consent and withdrawal records, and Agent anti-replay metadata are handled under the account retention rules in this section. |
| Account-, device-, binding-, and identity-related records | Retained while the account exists, and deleted after account closure or a deletion request. Sessions and pending claim links have their own expiration periods. |
| Website and server community | No age-based automatic deletion. The website post-deletion path clears title/body and retains a deletion marker and related metadata; hiding/deleting a post is not physical deletion of every related record. |
| D1 quota counters | Daily maintenance deletes minute buckets older than the previous minute and day buckets before the current day; these are not permanent raw-request logs. |
| D1 mirrored daily operations metrics | Cleaned with a 400-day cutoff, separate from 90-day search-query rollups. |
| Indexer catalog, source links, runs, install metadata cache and public-chain projections; Semantic public documents/vectors | No general age-based automatic deletion. Updates, reorg rollback and retired-vector cleanup are not personal-data retention periods. Query-vector cache validity defaults to 24 hours, configurable; expiry checks are not immediate physical deletion of all storage. |
| Subscription and unsubscribe records | Retained while the account exists, and deleted after account closure or a deletion request. You can request deletion of subscription records not linked to an account using the email address below. The expiration periods for confirmation and unsubscribe links are set out in Section 5. |
| Backups | Retained for 30 days; expired backups are automatically cleared after a new backup is completed and verified. |
| Provider and edge logs | Retained under each provider’s own policies. Providers are listed in Section 6. |

Agent local activity records are retained on the rolling `backfillWindowDays=30` basis described in Section 3. Other account-related personal information without an automatic deletion period is retained while the account exists, and deleted after account closure or a deletion request. Addresses, transactions, and records on public blockchains cannot be deleted.

You can email [privacy@hanamesh.com](mailto:privacy@hanamesh.com) to request access to, correction of, or deletion of personal information, withdraw consent, or submit a complaint. After verifying your identity, we will process the request and respond within 30 days of receiving your email. The laws where you live may provide additional rights, including the right to complain to your local data protection authority. This service is not intended for users under 16. If you believe we have collected personal information from a user under 16, contact us at the email address above and we will process the deletion request.

## 8. Updates and contact

We will post updates and their effective dates on this page. For privacy questions, email [privacy@hanamesh.com](mailto:privacy@hanamesh.com).

## 9. Cookies and information sent externally

This section was checked against website `v0.2.0-rc.223` and identity service `v0.7.3` (Better Auth `1.7.7`). It describes source-defined behavior when each feature is used, rather than a browser or provider-console audit of every deployment. The following are the full HTTPS cookie names.

### 9.1 Cookie names, purposes and lifetimes

| Cookie name | Set by | Purpose and trigger | Lifetime | Necessary? |
| --- | --- | --- | --- | --- |
| `__Secure-hanamesh_identity.session_token` | Our identity service, returned through the website's same-origin proxy | Maintains the account session after GitHub or wallet sign-in; contains a signed session token | Default `604800` seconds (7 days), sliding on controlled activity, with a default absolute limit of `2592000` seconds (30 days) from original sign-in; configurable. Sign-out or invalidation may end it earlier | Required for signed-in features; public browsing does not require sign-in. |
| `__Secure-hanamesh_identity.state` | Our identity service, returned through the website's same-origin proxy | Binds the initiating browser to a GitHub sign-in/linking OAuth callback and prevents request forgery; not an advertising identifier | `300` seconds (5 minutes); cleared when the callback state is successfully parsed. The separate database authorization state lasts 10 minutes, which is not this cookie's lifetime | Required for the GitHub OAuth flow. |
| `hm_search_session` | Our website Worker | Creates a random session identifier on a logged-search request to associate on-site searches and clicks; signed-in search records can be linked to an account, as described in section 4 | `1800` seconds (30 minutes), renewed on each logged search; expires after 30 minutes without search activity | Used for session association in current search logging; not required for sign-in or basic browsing, and not a cross-site tracking identifier. |

All three use `HttpOnly`, `Secure` and `SameSite=Lax`, without a cross-domain `Domain` attribute. The search cookie uses `Path=/`; identity cookie paths follow the identity service base path, or `/` when absent. The website proxies identity requests through `/hm`. These cookies are not automatically shared with GitHub. Non-HTTPS local identity configurations omit the `__Secure-` name prefix.

Session cookie caching is disabled and account-cookie storage is not enabled; optional dependency cache cookies are not listed as cookies currently used by the site. The separate community development-login cookie is issued only on loopback with the development switch enabled, rather than for public website sign-in. When you choose a language, the choice is kept in the first-party cookie `hanamesh-language` (`Path=/`, one year, `SameSite=Lax`, `Secure` over HTTPS) so pages open in that language on later visits; it is not set until you choose.

We currently use no third-party analytics cookies, advertising cookies or cross-site tracking cookies, and currently provide no cookie-consent pop-up. The first-party search session above still supports the search analytics described in section 4; this is not a promise that the site performs no analytics. Before introducing analytics or tracking services, we will update this section and provide corresponding choices and a consent panel at the bottom of the page.

### 9.2 Disclosure of information sent externally

The table presents browser-side call paths by recipient, information category and purpose for the external-transmission rules under Japan's Telecommunications Business Act in effect since 2023. Transfers depend on the page or action; opening any page does not trigger every transfer below. Server-side processing in section 6 applies separately.

| Recipient and trigger | Information sent | Purpose |
| --- | --- | --- |
| Cloudflare: when accessing the website, APIs or resources it hosts | Connection IP, requested URL/path and parameters, browser request headers such as User-Agent; cookies applicable to the path and request content actively submitted by the user | Worker/static-resource delivery, API proxying and request processing. |
| GitHub (`github.com`): authorization-page navigation after choosing GitHub sign-in or account linking | Connection IP, browser request metadata, OAuth application ID, callback URL, random `state`, requested scopes `read:user` / `read:org`, and dependency-generated PKCE parameters | GitHub authorization and account linking. Code-to-token exchange and profile retrieval happen in the identity service; the browser does not send the client secret. |
| GitHub resource hosts (`raw.githubusercontent.com`, `camo.githubusercontent.com`): when permitted images in a plugin guide load | Connection IP, image URL and browser request headers. Images use `referrerPolicy=no-referrer`, omitting the page Referer | Display upstream README images; not every guide loads images. |
| The deployment-configured chain RPC: transaction preparation, latest-block reads and gas estimation | Connection IP and JSON-RPC methods/parameters, including blocks, `from` / `to` addresses, call `data` and `value` | Read chain state and estimate transactions. This version's staging configuration uses BNB Chain testnet endpoint `bsc-testnet-dataseed.bnbchain.org`; its root configuration uses `rpc.sepolia.org`. These source settings do not establish the active production provider. |
| The user's selected wallet provider, through an injected EIP-1193 browser provider: connection, signing, network changes or transaction submission | Address/network requests, sign-in messages, chain configuration and user-confirmed transaction parameters; downstream network recipients depend on the wallet's configuration | Connect a wallet, prove address control, select a network and submit transactions. Source code does not prescribe one wallet brand or all of its downstream RPC providers. |

Your browser first requests a same-origin endpoint on our site. Data exchanged between our server and providers is described in Sections 5 and 6.
