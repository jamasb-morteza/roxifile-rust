import type { Locale } from './catalog-ui.ts';

const PERSIAN_SCRIPT = /[\u0600-\u06FF]/;
const HTTP_ONLY_LABEL = /^HTTP \d{3}$/i;

const TECHNICAL_PATTERNS: readonly RegExp[] = [
    /\bsqlx\b/i,
    /\bSELECT\s+.+\s+FROM\b/i,
    /\bINSERT\s+INTO\b/i,
    /\bUPDATE\s+\S+\s+SET\b/i,
    /\bDELETE\s+FROM\b/i,
    /\bpanicked at\b/i,
    /\bstack backtrace\b/i,
    /\bthread\s+'[^']+'/i,
    /\berror returned from database\b/i,
    /\bECONNREFUSED\b/i,
];

const FIELD_LABELS_FA: Record<string, string> = {
    email: 'ایمیل',
    password: 'رمز عبور',
    current_password: 'رمز عبور فعلی',
    password_confirmation: 'تکرار رمز عبور',
    name: 'نام',
    totp_code: 'کد تأیید دومرحله‌ای',
    code: 'کد تأیید',
    recipient: 'گیرنده تلگرام',
    identifier: 'شناسه حساب',
    token: 'توکن',
    reason: 'دلیل',
    title: 'عنوان',
    url: 'نشانی اینترنتی',
    query: 'عبارت جستجو',
    parent_id: 'پوشه مقصد',
    directory: 'پوشه',
    per_page: 'تعداد در صفحه',
    page: 'شماره صفحه',
};

const MESSAGE_MAP_FA: ReadonlyArray<readonly [RegExp, string]> = [
    [
        /^Type DELETE to confirm permanent account deletion\.?$/i,
        'برای تأیید حذف دائمی حساب، عبارت DELETE را وارد کنید.',
    ],
    [
        /^You are the last administrator; assign another administrator before deleting this account\.?$/i,
        'شما آخرین مدیر سیستم هستید؛ پیش از حذف حساب، مدیر دیگری تعیین کنید.',
    ],
    [
        /^Active managed Telegram drives for other users depend on this account\.?$/i,
        'درایوهای مدیریت‌شدهٔ تلگرام سایر کاربران به این حساب وابسته هستند.',
    ],
    [
        /^Finish or cancel active transfers before deleting your account\.?$/i,
        'پیش از حذف حساب، انتقال‌های فعال را تمام یا لغو کنید.',
    ],
    [/^Unknown consent purpose\.?$/i, 'موضوع رضایت نامعتبر است.'],
    [
        /^Protected \(ROXIF001\) tracks cannot be published to the public music showcase\.?$/i,
        'قطعات محافظت‌شده (ROXIF001) را نمی‌توان در معرفی عمومی موسیقی منتشر کرد.',
    ],
    [
        /^Protected \(ROXIF001\) tracks cannot be sent to AI drafting\.?$/i,
        'قطعات محافظت‌شده (ROXIF001) را نمی‌توان برای پیش‌نویس هوش مصنوعی ارسال کرد.',
    ],
    [
        /^Enable AI processing in Consent Center or AI preferences before generating a music story draft\.?$/i,
        'پیش از تولید پیش‌نویس معرفی موسیقی، پردازش هوش مصنوعی را در مرکز رضایت یا تنظیمات AI فعال کنید.',
    ],
    [/^Release year must be between 1850 and 2100\.?$/i, 'سال انتشار باید بین ۱۸۵۰ تا ۲۱۰۰ باشد.'],
    [/^Lyrics format must be plain or lrc\.?$/i, 'قالب متن شعر باید plain یا lrc باشد.'],
    [/^Comment cannot be empty\.?$/i, 'متن دیدگاه نمی‌تواند خالی باشد.'],
    [
        /^Policy version is outdated; review the current version before granting consent\.?$/i,
        'نسخهٔ سیاست قدیمی است؛ پیش از تأیید، نسخهٔ فعلی را بررسی کنید.',
    ],
    [
        /^Grant music taste insights consent before syncing signals\.?$/i,
        'پیش از همگام‌سازی سیگنال‌ها، مجوز تحلیل سلیقهٔ موسیقی را فعال کنید.',
    ],
    [
        /^Grant selected file contributions consent before contributing a file\.?$/i,
        'پیش از مشارکت فایل، مجوز مشارکت انتخابی فایل‌ها را فعال کنید.',
    ],
    [
        /^Protected \(ROXIF001\) files cannot be contributed or shared with optional programs\.?$/i,
        'فایل‌های محافظت‌شده (ROXIF001) را نمی‌توان در برنامه‌های اختیاری به اشتراک گذاشت.',
    ],
    [
        /^Select at least one folder for folder-scoped or MCP tokens\.?$/i,
        'برای توکن‌های محدود به پوشه یا MCP حداقل یک پوشه انتخاب کنید.',
    ],
    [
        /^Grant the matching Consent Center permission before creating this token\.?$/i,
        'پیش از ساخت این توکن، مجوز متناظر را در مرکز رضایت فعال کنید.',
    ],
    [
        /^Grant the separate AI model training consent before enabling model training\.?$/i,
        'پیش از فعال‌سازی آموزش مدل، مجوز جداگانهٔ آموزش مدل هوش مصنوعی را تأیید کنید.',
    ],
    [
        /^Consent for this AI\/MCP access mode is not currently active\.?$/i,
        'رضایت مربوط به این حالت دسترسی AI/MCP در حال حاضر فعال نیست.',
    ],
    [/^Folder is outside this token's scope\.?$/i, 'این پوشه خارج از محدودهٔ مجاز توکن است.'],
    [/^This MCP token is read-only\.?$/i, 'این توکن MCP فقط‌خواندنی است.'],
    [/^Token usage limit reached or token revoked\.?$/i, 'سقف استفاده از توکن به پایان رسیده یا توکن باطل شده است.'],
    [/^Operational alert not found\.?$/i, 'هشدار عملیاتی پیدا نشد.'],
    [/^Local volume storage is disabled\.?$/i, 'فضای ذخیره‌سازی حجم محلی غیرفعال است.'],
    [/^Local volume storage is read-only\.?$/i, 'حجم محلی در حالت فقط‌خواندنی است.'],
    [
        /^Persistent volume marker missing; mount not verified\.?$/i,
        'نشانگر حجم پایدار پیدا نشد؛ اتصال دیسک تأیید نشده است.',
    ],
    [/^Persistent volume marker does not match this object\.?$/i, 'نشانگر حجم پایدار فعلی با این فایل همخوانی ندارد.'],
    [/^Local volume storage quota exceeded\.?$/i, 'سهمیهٔ حجم ذخیره‌سازی محلی پر شده است.'],
    [/^Local volume object not found\.?$/i, 'فایل در حجم ذخیره‌سازی محلی پیدا نشد.'],
    [
        /^Only verified unprotected catalog files can be stored on the local volume\.?$/i,
        'فقط فایل‌های تأییدشده و رمزنشدهٔ کاتالوگ را می‌توان روی حجم محلی ذخیره کرد.',
    ],
    [/^Local volume integrity verification failed\.?$/i, 'تأیید یکپارچگی فایل روی حجم محلی ناموفق بود.'],
    [/^Empty objects cannot be uploaded to Telegram\.?$/i, 'فایل‌های خالی را نمی‌توان در تلگرام بارگذاری کرد.'],
    [
        /^Source S3 object changed during transfer\.?$/i,
        'محتوای فایل مبدأ در S3 هنگام انتقال تغییر کرد؛ انتقال متوقف شد.',
    ],
    [
        /^Verified on Telegram, but deleting source S3 object failed; retry settlement\.?$/i,
        'فایل در تلگرام تأیید شد، اما حذف نسخهٔ مبدأ از S3 ناموفق بود؛ تکمیل انتقال را دوباره امتحان کنید.',
    ],
    [/^Gallery album unavailable\.?$/i, 'آلبوم گالری در دسترس نیست.'],
    [/^An album with this name already exists\.?$/i, 'آلبومی با این نام از قبل وجود دارد.'],
    [/^Invalid album name\.?$/i, 'نام آلبوم نامعتبر است.'],
    [/^Invalid album description\.?$/i, 'توضیحات آلبوم نامعتبر است.'],
    [/^Invalid gallery month filter\.?$/i, 'فیلتر ماه گالری نامعتبر است.'],
    [/^EXIF extraction is only supported for images\.?$/i, 'استخراج اطلاعات EXIF فقط برای تصاویر پشتیبانی می‌شود.'],
    [
        /^Only verified photos and videos can be added to a gallery album\.?$/i,
        'فقط عکس‌ها و ویدیوهای تأییدشده را می‌توان به آلبوم اضافه کرد.',
    ],
    [/^Select at least one media item\.?$/i, 'حداقل یک رسانه را انتخاب کنید.'],
    [/^Too many gallery items in one request\.?$/i, 'تعداد موارد انتخاب‌شده بیش از حد مجاز است.'],
    [/^Managed Telegram drive not found\.?$/i, 'درایو مدیریت‌شدهٔ تلگرام پیدا نشد.'],
    [/^A vault already exists for this managed drive\.?$/i, 'برای این درایو مدیریت‌شده قبلاً Vault ساخته شده است.'],
    [
        /^Telegram needs review before this copy can finish/i,
        'برای تکمیل کپی، نتیجهٔ ارسال را در تلگرام بررسی کنید. فایل را دوباره نفرستید.',
    ],
    [/^Telegram upload paused/i, 'بارگذاری تلگرام موقتاً متوقف شده است. وضعیت آپلود را برای ادامه بررسی کنید.'],
    [/^Telegram upload failed/i, 'ارسال به تلگرام ناموفق بود. پیش از تلاش دوباره، وضعیت آپلود را بررسی کنید.'],
    [
        /^Device copies paused while the Mesh fleet limit is active/i,
        'تا وقتی سقف مشترک پهنای باند Mesh فعال است، کپی بین تلگرام و دستگاه متوقف می‌ماند.',
    ],
    [
        /^Source verification failed\. Nothing was published/i,
        'محتوای فایل با نسخهٔ اولیه یکسان نبود. فایلی در تلگرام منتشر نشد.',
    ],
    [
        /^Legacy transfer lacks destination evidence/i,
        'رسید مقصد برای این انتقال قدیمی موجود نیست. پیش از کپی دوباره، مبدأ و مقصد را بررسی کنید.',
    ],
    [/^Device rejected the transfer/i, 'دستگاه انتقال را نپذیرفت. مسیر، محتوای فایل و فضای خالی را بررسی کنید.'],
    [
        /^Could not resume\. Check the source file/i,
        'ادامهٔ انتقال ممکن نشد. فایل مبدأ، اتصال تلگرام و سرویس انتقال را بررسی کنید.',
    ],
    [
        /^(?:Mesh publication already authorized|Telegram publication already started)/i,
        'ثبت فایل در مقصد شروع شده است. برای جلوگیری از تکرار ارسال، منتظر تأیید مقصد بمانید.',
    ],
    [
        /^Select an available, verified, unprotected Telegram upload/i,
        'یک فایل در دسترس و تأییدشدهٔ تلگرام را انتخاب کنید که با کلید دستگاه رمزگذاری نشده باشد.',
    ],
    [/^Reserved or oversized Mesh path/i, 'مسیر پوشهٔ Mesh بیش از حد طولانی است یا نام رزروشده دارد.'],
    [
        /these credentials do not match our records|invalid email or password|invalid credentials/i,
        'ایمیل یا رمز عبور نادرست است.',
    ],
    [/current password is incorrect|provided password does not match|current password/i, 'رمز عبور فعلی نادرست است.'],
    [/72 bytes|password is too long|exceeds 72/i, 'رمز عبور بیش از حد طولانی است (حداکثر ۷۲ بایت).'],
    [
        /invalid(?: or expired)? (?:two-factor|totp|recovery) code|two-factor.*invalid|totp.*invalid/i,
        'کد تأیید دومرحله‌ای یا کد بازیابی نامعتبر است.',
    ],
    [/account.*suspended|suspended account/i, 'این حساب کاربری مسدود شده است.'],
    [
        /too many (?:attempts|requests)|rate limit|try again in/i,
        'تعداد تلاش‌ها بیش از حد مجاز است. لطفاً کمی بعد دوباره تلاش کنید.',
    ],
    [
        /invalid or expired(?: reset)? link|reset link.*invalid|token.*expired/i,
        'پیوند یا توکن نامعتبر یا منقضی شده است.',
    ],
    [/webhook urls must use https/i, 'نشانی وب‌هوک باید از پروتکل HTTPS و بدون اطلاعات ورود باشد.'],
    [/webhook host cannot target local/i, 'نشانی وب‌هوک نمی‌تواند به آدرس‌های محلی اشاره کند.'],
    [/webhook host cannot target private/i, 'نشانی وب‌هوک نمی‌تواند به آدرس‌های شبکه خصوصی یا محلی اشاره کند.'],
    [/invalid webhook name/i, 'نام وب‌هوک نامعتبر است.'],
    [/invalid webhook url/i, 'نشانی وب‌هوک نامعتبر است.'],
    [/invalid api token name/i, 'نام توکن API نامعتبر است.'],
    [/invalid collaborator email/i, 'ایمیل همکار نامعتبر است.'],
    [/playlist unavailable/i, 'لیست پخش در دسترس نیست.'],
    [/not permitted to add tracks to this playlist/i, 'اجازهٔ افزودن قطعه به این لیست پخش را ندارید.'],
    [/invalid playlist name/i, 'نام لیست پخش نامعتبر است.'],
    [/playlist folder already exists/i, 'پوشه لیست پخش با این نام از قبل وجود دارد.'],
    [/smart playlists cannot be collaborative/i, 'لیست‌های پخش هوشمند نمی‌توانند مشترک باشند.'],
    [/cannot manually edit smart playlist/i, 'امکان ویرایش دستی قطعات لیست پخش هوشمند وجود ندارد.'],
    [
        /spool quota exceeded or configuration differs from the persisted budget/i,
        'سهمیه یا پیکربندی فضای موقت سرور (Spool) با وضعیت ذخیره‌شده همخوانی ندارد یا پر شده است.',
    ],
    [
        /refresh your chats and confirm the exact telegram recipient/i,
        'گفت‌وگوها را تازه‌سازی کنید و نام و شناسهٔ گیرنده را دوباره تأیید کنید.',
    ],
    [
        /recipient drives require manual selection/i,
        'درایو گیرنده فقط دستی انتخاب می‌شود و نمی‌توانید نام آن را تغییر دهید.',
    ],
    [/sign in to a personal telegram connection first/i, 'ابتدا وارد حساب شخصی تلگرام شوید.'],
    [
        /telegram dialog scan timed out/i,
        'دریافت فهرست کانال‌ها و چت‌های تلگرام بیش از حد طول کشید. وضعیت پروکسی را بررسی و دوباره تلاش کنید.',
    ],
    [
        /authorize this telegram connection before browsing/i,
        'ابتدا این اتصال تلگرام را در تنظیمات حساب تأیید و فعال کنید.',
    ],
    [/storage quota exceeded|quota exceeded/i, 'سهمیه فضای ذخیره‌سازی پر شده است.'],
    [/invalid(?: [a-z_]+)? identifier/i, 'شناسه واردشده نامعتبر است.'],
    [/^Invalid inbox duplicate policy/i, 'سیاست مدیریت فایل‌های تکراری صندوق ورودی نامعتبر است.'],
    [/^Telegram Inbox is not enabled for this drive/i, 'صندوق ورودی تلگرام برای این درایو فعال نیست.'],
    [
        /^Private Group Drives are not currently accepting connections/i,
        'درایوهای گروه خصوصی در حال حاضر اتصال جدید نمی‌پذیرند.',
    ],
    [
        /^User must be a member of the workspace before receiving a workspace drive grant/i,
        'کاربر باید ابتدا عضو فضای کاری باشد تا دسترسی درایو فضای کاری دریافت کند.',
    ],
    [
        /^This user already has an active grant on this Group Drive/i,
        'این کاربر هم‌اکنون دسترسی فعال روی این درایو گروهی دارد.',
    ],
    [
        /^Only the Group Drive owner can change the deletion policy/i,
        'فقط مالک درایو گروهی می‌تواند سیاست حذف را تغییر دهد.',
    ],
    [/^Only the Group Drive owner can revoke this drive/i, 'فقط مالک درایو گروهی می‌تواند اتصال آن را قطع کند.'],
    [
        /^Only the Group Drive owner can assign the manager role/i,
        'فقط مالک درایو گروهی می‌تواند نقش مدیر را اختصاص دهد.',
    ],
    [
        /^Only workspace owners or managers can link or grant a Group Drive/i,
        'فقط مالک یا مدیر فضای کاری می‌تواند درایو گروهی را متصل یا به اشتراک بگذارد.',
    ],
    [/authentication required/i, 'برای انجام این عملیات باید وارد حساب کاربری شوید.'],
    [
        /invalid telegram proxy selection|include the proxy list when changing/i,
        'حداکثر ۱۰ پروکسی متفاوت انتخاب کنید و تعداد تلاش را بین ۱ تا ۱۰ بگذارید.',
    ],
    [
        /telegram.*(?:code|recipient).*(?:invalid|expired)|invalid telegram/i,
        'کد یا شناسه تلگرام نامعتبر یا منقضی شده است.',
    ],
    [
        /only personal telegram accounts can create channels or groups automatically/i,
        'فقط حساب‌های شخصی تلگرام می‌توانند به‌صورت خودکار کانال یا گروه بسازند.',
    ],
    [
        /authorize this telegram connection before creating a channel or group/i,
        'ابتدا این اتصال تلگرام را تأیید و فعال کنید، سپس کانال یا گروه بسازید.',
    ],
    [
        /telegram connection is currently busy in another process/i,
        'این اتصال تلگرام هم‌اکنون در پردازش دیگری در حال انجام است؛ لحظاتی بعد دوباره تلاش کنید.',
    ],
    [
        /telegram sign-in needs a data center change|telegram requires DC migration review/i,
        'تلگرام برای ورود، مرکز دادهٔ دیگری را تعیین کرده است. ورود را روی همین اتصال تکرار کنید. اگر خطا ادامه داشت، با مدیر سامانه تماس بگیرید.',
    ],
    [
        /could not connect to telegram through the assigned proxy route/i,
        'اتصال به تلگرام از طریق پروکسی انتخاب‌شده برقرار نشد. سلامت پروکسی را بررسی کنید.',
    ],
    [
        /no enabled proxy is available for this telegram connection/i,
        'پروکسی‌های این اتصال در دسترس نیستند. در تنظیمات اتصال، یک پروکسی فعال انتخاب کنید.',
    ],
    [
        /a selected proxy is unavailable or the telegram connection changed/i,
        'یکی از پروکسی‌های انتخاب‌شده در دسترس نیست یا اتصال تلگرام تغییر کرده است. اطلاعات اتصال و پروکسی‌ها را تازه کنید.',
    ],
    [
        /telegram did not respond in time over the assigned route|timed out connecting to telegram/i,
        'تلگرام در مهلت تعیین‌شده پاسخ نداد. کمی بعد دوباره تلاش کنید.',
    ],
    [
        /telegram worker stopped responding/i,
        'پردازش تلگرام پاسخ نمی‌دهد. سرویس تلگرام (tg-sync) را دوباره راه‌اندازی کنید.',
    ],
    [/telegram session supervisor is unavailable/i, 'سرویس تلگرام در دسترس نیست. وضعیت اجرای tg-sync را بررسی کنید.'],
    [/telegram operation queue timed out/i, 'نوبت این درخواست نرسید. کمی بعد دوباره تلاش کنید.'],
    [/telegram network connection was interrupted/i, 'ارتباط با تلگرام قطع شد. اتصال شبکه را بررسی و دوباره تلاش کنید.'],
    [/telegram session is not authorized/i, 'در تنظیمات حساب، اتصال تلگرام را دوباره تأیید کنید.'],
    [/telegram sync progress changed/i, 'وضعیت همگام‌سازی تغییر کرده است. فهرست را تازه و دوباره تلاش کنید.'],
    [/telegram history did not advance/i, 'تلگرام صفحهٔ بعدی را برنگرداند. برای ادامه دوباره تلاش کنید.'],
    [/telegram session or resource state changed/i, 'وضعیت اتصال یا منبع تلگرام تغییر کرده است. فهرست را تازه کنید.'],
    [/telegram resource unavailable/i, 'این منبع تلگرام در دسترس نیست. دسترسی حساب به کانال را بررسی کنید.'],
    [/telegram operation unavailable/i, 'عملیات تلگرام انجام نشد. وضعیت اتصال را بررسی و دوباره تلاش کنید.'],
    [/sync response interrupted/i, 'پاسخ همگام‌سازی قطع شد. پیش از تلاش دوباره، وضعیت منبع را بررسی کنید.'],
    [
        /the server did not respond in time/i,
        'سرور در مهلت تعیین‌شده پاسخ نداد. پیش از تلاش دوباره، وضعیت اتصال را بررسی کنید.',
    ],
    [/connection to the server was lost/i, 'ارتباط با سرور قطع شد. اتصال شبکه را بررسی و دوباره تلاش کنید.'],
    [
        /live telegram (?:client runtime|authentication) (?:is disabled|requires)/i,
        'موتور زنده تلگرام در این بیلد سرور فعال نیست.',
    ],
    [
        /telegram account is already linked to another active connection/i,
        'این حساب تلگرام هم‌اکنون به اتصال فعال دیگری متصل است. ابتدا آن اتصال را قطع کنید.',
    ],
    [
        /telegram (?:authorization|qr) challenge (?:expired|ended)/i,
        'مهلت کد یا لینک ورود تلگرام به پایان رسید. لطفاً دوباره درخواست دهید.',
    ],
    [
        /no code was requested\. use telegram qr sign-in/i,
        'کدی درخواست نشد. برای ورود با حساب فعلی از QR استفاده کنید یا «تغییر حساب» را بزنید.',
    ],
    [
        /this connection has account-specific data or settings/i,
        'فایل‌ها، درایوها یا تنظیمات این اتصال به حساب قبلی وابسته‌اند. برای حساب جدید، اتصال جداگانه بسازید.',
    ],
    [
        /this connection belongs to a different telegram account/i,
        'این اتصال به حساب تلگرام دیگری تعلق دارد. با حساب قبلی وارد شوید یا «تغییر حساب» را بزنید.',
    ],
    [
        /only pending telegram connections can be authorized/i,
        'این اتصال در حالت انتظار برای ورود نیست. وضعیت اتصال را تازه کنید یا دوباره دکمهٔ اتصال مجدد را بزنید.',
    ],
    [
        /only disconnected telegram connections can be reconnected/i,
        'این اتصال هم‌اکنون قطع نیست و نیازی به بازنشانی مجدد ندارد. وضعیت را تازه کنید.',
    ],
    [
        /another telegram authorization is already in progress/i,
        'یک فرایند ورود تلگرام دیگر هم‌اکنون در حال انجام است. ابتدا آن را تکمیل یا لغو کنید.',
    ],
    [
        /telegram sign-in was interrupted/i,
        'ورود به تلگرام نیمه‌کاره متوقف شد. چند لحظه صبر کنید و دوباره درخواست کد یا لینک ورود دهید.',
    ],
    [
        /telegram session data is invalid; please reconnect/i,
        'اطلاعات این نشست تلگرام نامعتبر شده است. روی اتصال مجدد بزنید و دوباره وارد شوید.',
    ],
    [/connection limit reached for your plan/i, 'به سقف مجاز تعداد اتصال‌های تلگرام در پلن فعلی خود رسیده‌اید.'],
    [/bot connection limit reached for your plan/i, 'به سقف مجاز اتصال ربات در پلن فعلی خود رسیده‌اید.'],
    [/dedicated channel limit reached for your plan/i, 'به سقف مجاز کانال‌های اختصاصی در پلن فعلی خود رسیده‌اید.'],
    [
        /maximum number of telegram drives reached for this connection/i,
        'به سقف مجاز تعداد درایو برای این اتصال رسیده‌اید.',
    ],
    [
        /concurrent upload limit reached for your plan/i,
        'به سقف مجاز آپلود هم‌زمان در پلن فعلی خود رسیده‌اید. منتظر پایان آپلودهای فعال بمانید.',
    ],
    [
        /cannot delete a connection that still has indexed telegram files/i,
        'این اتصال هنوز فایل فهرست‌شدهٔ تلگرام دارد. ابتدا داده‌هایش را به اتصال فعال منتقل کنید.',
    ],
    [
        /cannot delete a connection linked to music chats/i,
        'این اتصال به گفت‌وگوهای موسیقی متصل است. ابتدا داده‌هایش را به اتصال فعال منتقل کنید.',
    ],
    [
        /cannot delete a connection used for system messaging/i,
        'این اتصال برای پیام‌رسانی سیستمی استفاده می‌شود و قابل حذف نیست.',
    ],
    [
        /explicit owner confirmation is required to transfer dependencies/i,
        'برای انتقال وابستگی‌ها باید تأیید صریح مالک را علامت بزنید.',
    ],
    [
        /both connections must belong to the same verified telegram account id/i,
        'هر دو اتصال باید متعلق به یک شناسهٔ تأییدشدهٔ تلگرام باشند.',
    ],
    [
        /the destination connection must be authorized and healthy before consolidating/i,
        'اتصال مقصد باید فعال و سالم باشد تا انتقال وابستگی‌ها انجام شود.',
    ],
    [/cannot modify another administrator's plan or limits/i, 'امکان تغییر پلن یا محدودیت‌های مدیر دیگر وجود ندارد.'],
    [
        /connection limit reached/i,
        'به سقف مجاز تعداد اتصال‌های تلگرام رسیده‌اید. برای افزودن اتصال جدید، یکی از اتصال‌های قبلی را قطع کنید.',
    ],
    [/connection is already disconnected/i, 'این اتصال قبلاً قطع شده است.'],
    [
        /active authorization challenge is (?:not a qr login|qr login, not phone code)/i,
        'روش ورود فعال با این درخواست همخوانی ندارد. ورود را از ابتدا شروع کنید.',
    ],
    [
        /unexpected telegram session restore outcome/i,
        'پاسخ غیرمنتظره‌ای هنگام بازیابی نشست تلگرام دریافت شد. دوباره تلاش کنید.',
    ],
    [
        /telegram authorization challenge expired or unknown/i,
        'مهلت کد یا لینک ورود تلگرام به پایان رسیده است. دوباره درخواست کد یا لینک جدید دهید.',
    ],
    [
        /invalid or expired telegram verification code/i,
        'کد تأیید تلگرام نامعتبر است یا مهلت آن به پایان رسیده است. لینک بات را دوباره باز کنید و کد تازه بگیرید.',
    ],
    [/telegram verification is not configured/i, 'تأیید حساب از طریق بات تلگرام روی این سرور پیکربندی نشده است.'],
    [
        /telegram account is already linked to another user/i,
        'این حساب تلگرام قبلاً برای تأیید یا اتصال به یک حساب RoxiFile دیگر استفاده شده است.',
    ],
    [
        /another telegram account is already linked to this user/i,
        'حساب RoxiFile شما قبلاً به یک حساب تلگرام دیگر متصل شده است.',
    ],
    [/email verification is disabled/i, 'تأیید ایمیل فعلاً غیرفعال است. لطفاً از طریق بات تلگرام حساب خود را تأیید کنید.'],
    [/cannot issue an encrypted grant to yourself/i, 'امکان ایجاد دسترسی رمزنگاری‌شده برای خودتان وجود ندارد.'],
    [/encrypted grant not found/i, 'دسترسی رمزنگاری‌شده یافت نشد.'],
    [/encrypted grant has been revoked/i, 'این دسترسی رمزنگاری‌شده لغو شده است.'],
    [/encrypted grant has expired/i, 'مهلت این دسترسی رمزنگاری‌شده به پایان رسیده است.'],
    [/encrypted grant replay nonce rejected/i, 'کد یک‌بارمصرف دسترسی نامعتبر است. صفحه را تازه کنید و دوباره تلاش کنید.'],
    [
        /recipient device must be explicitly verified and trusted before granting access/i,
        'دستگاه گیرنده باید ابتدا تأیید و به‌عنوان دستگاه مورد اعتماد ثبت شود.',
    ],
    [/recipient device is not active/i, 'دستگاه گیرنده دیگر فعال نیست.'],
    [/recipient device is no longer active/i, 'دستگاه گیرنده دیگر فعال نیست.'],
    [/recipient device fingerprint mismatch/i, 'اثر انگشت دستگاه گیرنده مطابقت ندارد.'],
    [/owned file not found/i, 'فایل متعلق به شما یافت نشد.'],
];

function fieldLabelFa(rawField: string): string {
    const normalized = rawField.trim().toLowerCase().replace(/\s+/g, '_');
    return FIELD_LABELS_FA[normalized] ?? rawField.trim();
}

export function isTechnicalInternalError(message: string): boolean {
    const trimmed = message.trim();
    if (!trimmed) return false;
    return TECHNICAL_PATTERNS.some((pattern) => pattern.test(trimmed));
}

export function extractFirstValidationError(payload: unknown): {
    message: string | null;
    errors: Record<string, string> | null;
} {
    if (!payload || typeof payload !== 'object') {
        return { message: null, errors: null };
    }
    const data = payload as Record<string, unknown>;
    const normalizedErrors: Record<string, string> = {};
    let firstFieldError: string | null = null;

    if (data.errors && typeof data.errors === 'object' && !Array.isArray(data.errors)) {
        for (const [key, value] of Object.entries(data.errors as Record<string, unknown>)) {
            if (typeof value === 'string' && value.trim()) {
                normalizedErrors[key] = value.trim();
                if (!firstFieldError) firstFieldError = value.trim();
            } else if (Array.isArray(value)) {
                const firstItem = value.find(
                    (entry): entry is string => typeof entry === 'string' && entry.trim().length > 0,
                );
                if (firstItem) {
                    normalizedErrors[key] = firstItem.trim();
                    if (!firstFieldError) firstFieldError = firstItem.trim();
                }
            }
        }
    }

    const errors = Object.keys(normalizedErrors).length > 0 ? normalizedErrors : null;
    const rawMessage = typeof data.message === 'string' && data.message.trim() ? data.message.trim() : null;
    return {
        message: firstFieldError ?? rawMessage,
        errors,
    };
}

export function localizeValidationMessage(raw: string, locale: Locale): string {
    const trimmed = raw.trim();
    const fa = locale === 'fa';
    if (!trimmed) {
        return fa ? 'مقدار واردشده نامعتبر است.' : 'Invalid input.';
    }
    if (isTechnicalInternalError(trimmed)) {
        return fa
            ? 'ورودی یا درخواست معتبر نیست. لطفاً دوباره بررسی کنید.'
            : 'Invalid input or request. Please review and try again.';
    }
    if (!fa) {
        return trimmed;
    }
    if (PERSIAN_SCRIPT.test(trimmed)) {
        return trimmed;
    }

    let match = trimmed.match(/^The ([a-z0-9_ ]+?) field is required\.?$/i);
    if (match) return `فیلد «${fieldLabelFa(match[1])}» الزامی است.`;

    match = trimmed.match(/^The ([a-z0-9_ ]+?) (?:field )?must be a valid email address\.?$/i);
    if (match) return 'نشانی ایمیل واردشده معتبر نیست.';

    match = trimmed.match(/^The ([a-z0-9_ ]+?) (?:field )?must be at least (\d+) characters\.?$/i);
    if (match) return `فیلد «${fieldLabelFa(match[1])}» باید حداقل ${match[2]} کاراکتر باشد.`;

    match = trimmed.match(/^The ([a-z0-9_ ]+?) (?:field )?must not be greater than (\d+) characters\.?$/i);
    if (match) return `فیلد «${fieldLabelFa(match[1])}» نباید بیشتر از ${match[2]} کاراکتر باشد.`;

    match = trimmed.match(/^The ([a-z0-9_ ]+?) (?:field )?confirmation does not match\.?$/i);
    if (match) return `تکرار «${fieldLabelFa(match[1])}» با مقدار اصلی مطابقت ندارد.`;

    match = trimmed.match(/^The ([a-z0-9_ ]+?) (?:field )?has already been taken\.?$/i);
    if (match) return `این «${fieldLabelFa(match[1])}» قبلاً ثبت شده است.`;

    match = trimmed.match(/^The ([a-z0-9_ ]+?) (?:field )?must be at least (\d+)\.?$/i);
    if (match) return `مقدار «${fieldLabelFa(match[1])}» باید حداقل ${match[2]} باشد.`;

    match = trimmed.match(/^The ([a-z0-9_ ]+?) (?:field )?must not be greater than (\d+)\.?$/i);
    if (match) return `مقدار «${fieldLabelFa(match[1])}» نباید بیشتر از ${match[2]} باشد.`;

    match = trimmed.match(/^The ([a-z0-9_ ]+?) (?:field )?is invalid\.?$/i);
    if (match) return `مقدار فیلد «${fieldLabelFa(match[1])}» نامعتبر است.`;

    match = trimmed.match(
        /^You signed in with Telegram account (.+?), but this connection belongs to Telegram ID (\d+)\./i,
    );
    if (match) {
        return `شما با حساب تلگرام ${match[1]} وارد شدید، اما این اتصال به شناسهٔ تلگرام ${match[2]} متعلق است. با حساب ${match[2]} وارد شوید یا یک اتصال جداگانه بسازید.`;
    }

    match = trimmed.match(/^Telegram account (.+?) is already active on your connection "(.+?)" \(#(\d+)\)\./i);
    if (match) {
        return `حساب تلگرام ${match[1]} هم‌اکنون روی اتصال «${match[2]}» (#${match[3]}) شما فعال است. از همان اتصال استفاده کنید یا ابتدا آن را قطع کنید.`;
    }

    match = trimmed.match(/^Telegram account (.+?) is already linked to another active connection/i);
    if (match) {
        return `حساب تلگرام ${match[1]} هم‌اکنون روی اتصال فعال دیگری در حساب شما متصل است. ابتدا آن اتصال را قطع کنید.`;
    }

    for (const [pattern, translation] of MESSAGE_MAP_FA) {
        if (pattern.test(trimmed)) return translation;
    }

    return trimmed;
}

export function localizeServerError(
    status: number | null,
    serverMessage: string | null | undefined,
    locale: Locale,
): string {
    const fa = locale === 'fa';
    const cleaned = typeof serverMessage === 'string' ? serverMessage.trim() : '';

    if (cleaned && !HTTP_ONLY_LABEL.test(cleaned) && !isTechnicalInternalError(cleaned)) {
        if (fa) {
            const localized = localizeValidationMessage(cleaned, 'fa');
            if (localized !== cleaned || PERSIAN_SCRIPT.test(localized)) {
                return localized;
            }
        } else if (cleaned.length <= 360) {
            return cleaned;
        }
    }

    if (status === 400) {
        return fa ? 'درخواست نامعتبر است. ورودی‌ها را بررسی کنید.' : 'Invalid request. Please check your input.';
    }
    if (status === 401 || status === 419) {
        return fa ? 'نشست منقضی شده است. صفحه را دوباره بارگذاری کنید.' : 'Session expired. Reload the page.';
    }
    if (status === 403) {
        return fa ? 'شما مجوز انجام این عملیات را ندارید.' : 'You do not have permission for this action.';
    }
    if (status === 404) {
        return fa
            ? 'آیتم یا مقصد در دسترس نیست. صفحه را تازه‌سازی کنید.'
            : 'Entry or destination unavailable. Refresh the page.';
    }
    if (status === 409) {
        return fa
            ? 'تداخل نام، مقصد نامعتبر یا وضعیت غیرمجاز. هیچ تغییر گروهی ناقصی ثبت نشد.'
            : 'Name conflict, invalid destination, or unavailable state. No partial bulk changes were saved.';
    }
    if (status === 410) {
        return fa
            ? 'مهلت این درخواست به پایان رسیده است؛ لطفاً دوباره شروع کنید.'
            : 'This request has expired. Please start again.';
    }
    if (status === 413) {
        return fa ? 'حجم فایل یا درخواست بیش از حد مجاز است.' : 'Request or file exceeds the allowed size limit.';
    }
    if (status === 422) {
        return fa
            ? 'لطفاً مقادیر واردشده را بررسی کرده و دوباره تلاش کنید.'
            : 'Please check the highlighted fields and try again.';
    }
    if (status === 429) {
        return fa
            ? 'تعداد درخواست‌ها بیش از حد مجاز است. کمی صبر کنید و دوباره تلاش کنید.'
            : 'Too many requests. Please wait a moment and try again.';
    }
    if (status === 507) {
        return fa
            ? 'سهمیه فضای ذخیره‌سازی پر شده است. پیش از تلاش دوباره فضا آزاد کنید.'
            : 'Storage quota exceeded. Free space or adjust quota before retrying.';
    }
    if (status === 502 || status === 503 || status === 504) {
        return fa
            ? 'سرویس موقتاً در دسترس نیست (' + status + '). لطفاً کمی بعد دوباره تلاش کنید.'
            : 'Service temporarily unavailable (' + status + '). Please try again shortly.';
    }

    return fa
        ? 'عملیات انجام نشد' + (status ? ' (' + status + ')' : '') + '؛ قبل از تلاش دوباره وضعیت را بررسی کنید.'
        : 'Request failed' + (status ? ' (' + status + ')' : '') + '. Check the current state before retrying.';
}
