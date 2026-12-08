# DeviceLab

**فحص العتاد وتشخيصه بأدلة قابلة للتحقق.**
من [ZeidexSoft](https://zeidexsoft.com)، برخصة Apache-2.0.

> **الإصدار 0.3.0.** محرّك التشخيص، ومحوّل Linux، وسلسلة الأدلة، وصيغ التقارير
> الخمس، ولوحة التحكم، وتشغيل النموذج المحلي، ومسار التحديث الموقّع، وحزم Linux
> منفّذة. **المنصة المدعومة هي Linux.** محوّلا Windows وmacOS موجودان ومختبَران
> بملفات fixtures لكن لم يُشغَّلا على عتاد حقيقي، ولا يُبنى لهما مثبّت. لا يوجد
> مفتاح إصدار إنتاجي مثبَّت بعد، لذا تفشل قناة التحديث الرسمية مغلقة.
> التفاصيل في [docs/STATUS.md](docs/STATUS.md) و
> [docs/KNOWN-LIMITATIONS.md](docs/KNOWN-LIMITATIONS.md).

![لوحة تحكم DeviceLab بالعربية](docs/assets/screenshots/dashboard-arabic.png)

## القاعدة

**عدم اكتشاف مشكلة ليس دليلاً على سلامة المكوّن.**

كل نتيجة اختبار تحمل واحدة من ست حالات، ولا يُعدّ أي منها نجاحاً إلا `PASS`:

| الحالة | المعنى |
|---|---|
| `PASS` | نُفّذ الاختبار واجتاز الجهاز المعيار |
| `FAIL` | نُفّذ الاختبار وكشف مشكلة |
| `WARNING` | مؤشرات غير طبيعية دون جزم |
| `NOT_AVAILABLE` | المنصة أو الجهاز لا يوفّر البيانات (يُسجَّل السبب) |
| `NOT_TESTED` | لم يُنفّذ الاختبار (وضع أسرع، إلغاء، استبعاد) |
| `INCONCLUSIVE` | بيانات غير كافية للحكم |

كل نتيجة تحمل **دليلاً** (payload + SHA-256)، ووقت القياس، ومصدره، ودرجة ثقة.
التقارير مرتبطة بسلسلة hash ويمكن التحقق منها لاحقاً بالأمر `devicelab verify`.

الصحة والتغطية والثقة ثلاثة أرقام منفصلة. الفشل الحرج يحدّ الدرجة بـ59،
والتحذير على مكوّن حرج يحدّها بـ79، والتغطية دون 50% تجعل التقييم **مؤقتاً**.
تشغيل المحاكي يحمل `simulation: true` وبانراً ظاهراً، ولا يُعرض كدليل عتاد.

## البدء السريع

```bash
# فحص جهاز Linux حقيقي (procfs / sysfs / DMI)
cargo run -p devicelab-cli -- detect

# فحص كامل بكل الصيغ + قاعدة محلية
cargo run -p devicelab-cli -- run \
    --mode standard --out ./reports \
    --format json --format html --format csv --format pdf --format xlsx \
    --db ./devicelab.db

# محاكي عتاد حتمي (بدون جهاز)
cargo run -p devicelab-cli -- run \
    --simulate worn-phone --mode standard --out ./reports

# التحقق من البصمة وسلسلة الأدلة
cargo run -p devicelab-cli -- verify ./reports/<id>.json

# لوحة تحكم محلية للقراءة فقط (loopback فقط)
cargo run -p devicelab-cli -- serve --db ./devicelab.db --reports ./reports
# http://127.0.0.1:7717

# قياس الأداء
cargo run -p devicelab-cli -- bench --quick

# النموذج المحلي: تنزيل، تشغيل، ثم كتابة سرد
cargo run -p devicelab-cli -- ai pull
cargo run -p devicelab-cli -- ai serve
cargo run -p devicelab-cli -- ai compose ./reports/<id>.json --locale ar

# التحديث الموقّع: إنشاء مفتاح، ثم تحقق وتنزيل وتثبيت وتراجع
cargo run -p devicelab-cli -- update keygen --out ./release.seed
cargo run -p devicelab-cli -- update trust
cargo run -p devicelab-cli -- update download ./update.json \
    --signature ./update.json.sig --key <hex> --version 0.3.0 --dir ./staging

# تغطية الترجمة
cargo run -p devicelab-cli -- l10n check --min-percent 100
```

## ما أُضيف في 0.3.0

| المجال | الحالة |
|---|---|
| **النموذج المحلي** | مانيفست schema 2 يثبّت ملفَي GGUF حقيقيين (الحجم وSHA-256). `ai pull` يستأنف التنزيل ويتحقق قبل إعادة التسمية، و`3B` يتطلب `--accept-license`. `ai serve` يشرف على `llama-server` على loopback مع مهلة صحة وسجل أخطاء. |
| **التحديث الموقّع** | تنزيل قابل للاستئناف، تثبيت تحت `versions/<version>/`، كتابة `install.json` ذرّياً، تراجع، سجل، و`update sign` لخطوة الإصدار. استخراج الأرشيف يرفض traversal والروابط والأجهزة والتضخم المفرط. |
| **الحزم** | `.tar.gz` و`.deb` و`.rpm` وSBOM و`SHA256SUMS` عبر `scripts/package/package-linux.sh`، مفحوصة بـ`dpkg-deb` و`rpm`. لا مثبّت لمنصة غير متحقَّقة. |
| **منصات إضافية** | مزوّدا Windows وmacOS على HAL مشترك، باختبارَي fixtures (18 و15). `IMPLEMENTED_NOT_VERIFIED`: بلا تشغيل على عتاد وبلا مثبّت. |
| **لوحة التحكم** | سبعة عروض، خريطة مكوّنات تفاعلية، درج تفاصيل، عدّادات، سمتان، RTL، تقليل الحركة، طباعة، حبس تركيز، وحالات فراغ صادقة. |
| **الهوية** | هندسة واحدة، حروف IBM Plex Mono كمسارات، توليد SVG/PNG/ICO مع حارس انحراف. [BRAND_GUIDELINES.md](docs/BRAND_GUIDELINES.md). |
| **CI** | تحقق Linux، فحص بناء Windows/macOS، وظيفة حزم وSBOM، تدقيق تبعيات وتراخيص، فحص أسرار بإصدار مثبّت `trufflehog:3.100.1` يغطي فروق PR وكامل التاريخ، وسيرفر إصدار موقّع يدوي. |

اللوحة لا تعرض أرقاماً مُختلقة: كل عنصر يُرسم من قاعدة البيانات أو الـAPI،
والتشغيل الغائب يظهر غائباً.

![عرض التقارير](docs/assets/screenshots/reports-dark.png)

## البنية

```
apps/cli                     واجهة الأوامر + JSON + اختبارات
crates/common                الأنواع، رموز DL-E-*، JSON قانوني
crates/hardware-abstraction  HardwareProvider + المحاكي + exec/json HAL
crates/diagnostic-core       تعريفات الاختبارات + 15 اختباراً مدمجاً
crates/orchestrator          الجدولة، المهلة، الإلغاء، حارس الحرارة
crates/benchmark-engine      CPU / ذاكرة / تخزين اختياري + حراس معقولية
crates/scoring-engine        صحة × تغطية × ثقة + حدود حرجة
crates/evidence-engine       سلسلة أدلة SHA-256
crates/intelligence-engine   9 قواعد حتمية، نتائج AR/EN
crates/reporting-engine      JSON / HTML / CSV / PDF / XLSX + fingerprint
crates/database              SQLite، ترحيل v1→v2، سلسلة تدقيق
crates/security              منع traversal، تنظيف، إخفاء
crates/plugin-api            Ed25519 + إصدار API + hash (بلا تنفيذ)
crates/i18n                  Fluent، 16 لغة، تغطية قابلة للقياس
crates/ai-engine             حزمة أدلة، مانيفست، إشراف على السيرفر
crates/downloader            تنزيل قابل للاستئناف ومثبّت بالـhash
crates/api-server            JSON API + لوحة مدمجة (loopback)
crates/update-engine         مانيفستات، تنزيل، تثبيت محروس، تراجع، توقيع
adapters/linux               procfs / sysfs / DMI + fixtures
adapters/windows             CIM / PowerShell عبر exec HAL + fixtures
adapters/macos               system_profiler / sysctl / ioreg + fixtures
```

## نموذج التحقق

- `fingerprint` = SHA-256 لـ **canonical JSON** لمحتوى التقرير، باستثناء الحقل نفسه.
- كل سجل دليل يحمل hash السجل السابق.
- `devicelab verify` يعيد حساب البصمة والسلسلة وكل payload، ويفشل إن تغيّر أي حقل.
- رمز QR في HTML يحمل `devicelab://verify/<id>?sha256=<fingerprint>`.
- البصمة **سلامة وليست هوية**: من يعيد كتابة التقرير كاملاً يستطيع إعادة حسابها.
  توقيع التقارير من الناشر غير منفّذ؛ مانيفستات التحديث موقّعة.

## البناء والاختبار

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked -p devicelab-cli --bin devicelab
scripts/package/package-linux.sh --out dist
```

المتطلبات: Rust مستقر (edition 2024، `rust-version = 1.89`) و`gcc` لبناء SQLite
المضمّن. اختياري: Chromium لـ PDF للنص المشكَّل ولقطات اللوحة، و`smartctl`
لصحة التخزين، و`llama-server` للنموذج المحلي.

عدد الاختبارات وبصمة الملف التنفيذي وأحجام الحزم للبناء المسجَّل في
[docs/STATUS.md](docs/STATUS.md). هذه الأرقام تصف جهازاً واحداً، وليست وعداً
بأن البناء يعمل على جهازك.

## التوثيق

- [docs/STATUS.md](docs/STATUS.md) — المنفَّذ والمتحقَّق والمفتوح.
- [docs/KNOWN-LIMITATIONS.md](docs/KNOWN-LIMITATIONS.md) — القيود صراحة.
- [docs/REQUIREMENTS_TRACEABILITY.md](docs/REQUIREMENTS_TRACEABILITY.md) — المتطلب → الحالة → الدليل.
- [docs/audit/FULL_REPOSITORY_AUDIT.md](docs/audit/FULL_REPOSITORY_AUDIT.md) — العيوب والإصلاحات.
- [docs/RESEARCH_AND_DEPENDENCY_DECISIONS.md](docs/RESEARCH_AND_DEPENDENCY_DECISIONS.md) — قرارات التبعيات.
- [docs/PACKAGING.md](docs/PACKAGING.md) — الحزم والتوقيع.
- [docs/UPDATE_SYSTEM.md](docs/UPDATE_SYSTEM.md) — نموذج الثقة والأوامر.
- [docs/ai/AI_ARCHITECTURE.md](docs/ai/AI_ARCHITECTURE.md) — طبقة الشرح.
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — الطبقات.
- [docs/TEST-METHODOLOGY.md](docs/TEST-METHODOLOGY.md) — معيار كل اختبار.
- [docs/platforms/PLATFORM_SUPPORT_MATRIX.md](docs/platforms/PLATFORM_SUPPORT_MATRIX.md) —claims المنصات.
- [docs/ui/UI_AUDIT.md](docs/ui/UI_AUDIT.md) — مراجعة اللوحة.
- [docs/security/SECURITY_AUDIT.md](docs/security/SECURITY_AUDIT.md) — مراجعة أمنية داخلية.
- [docs/release/FINAL_IMPLEMENTATION_REPORT.md](docs/release/FINAL_IMPLEMENTATION_REPORT.md) — حكم الإصدار.
- [README.md](README.md) — English.

## الترخيص

Apache-2.0 — انظر [LICENSE](LICENSE) و[NOTICE](NOTICE). الاسم والشعار محميان
وفق [TRADEMARKS.md](TRADEMARKS.md). © ZeidexSoft — https://zeidexsoft.com
