# DeviceLab

**منصة فحص وتشخيص عتاد مع أدلة قابلة للتحقق.**
Hardware diagnostics with evidence-backed verdicts.

> **الإصدار:** `0.2.0`. المنفَّذ: محرّك التشخيص، طبقة تجريد العتاد، المنسّق،
> التقييم، الأدلة، التقارير الخمسة (JSON/HTML/CSV/PDF/XLSX)، قاعدة SQLite،
> محرّك القياس، منطق الأعطال، التحقق من الإضافات، محرّك التحديث الموقّع،
> السرد المدفوع بالأدلة، لوحة تحكم محلية، و16 لغة. **Linux فقط** حتى الآن؛
> المحوّلات الأخرى وبيئة الإقلاع وتطبيقات الهاتف وموقّع الإصدارات غير منفّذة.
> الحالة التفصيلية في [docs/STATUS.md](docs/STATUS.md) والقيود في
> [docs/KNOWN-LIMITATIONS.md](docs/KNOWN-LIMITATIONS.md).

**المستودع:** https://github.com/zeiad6/DeviceLab — لا يوجد إصدار ثنائي موقّع بعد.

![Operator console, dark theme](docs/assets/screenshots/dashboard-dark.png)

---

## المبدأ الأساسي

لا يجوز اعتبار عدم اكتشاف مشكلة دليلاً على سلامة المكوّن.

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

التقييم ثلاثة أرقام منفصلة — Health وCoverage وConfidence — ولا يُسمح لعطل حرج
بالاختفاء خلف متوسط مرتفع (فشل حرج يحدّ الدرجة بـ59، وتحذير على مكوّن حرج
يحدّها بـ79). إذا كانت التغطية أقل من 50% يُوسم التقييم **مؤقتاً (provisional)**
في JSON وفي HTML. تشغيل المحاكي يحمل `simulation: true` وبانراً ظاهراً، ولا
يُعرض أبداً كدليل عتاد.

## ماذا يعمل الآن

```bash
# 1) فحص جهاز حقيقي على Linux (procfs/sysfs/DMI)
cargo run -p devicelab-cli -- detect

# 2) فحص كامل بكل صيغ التقارير + قاعدة محلية
cargo run -p devicelab-cli -- run \
    --mode standard --out ./reports \
    --format json --format html --format csv --format pdf --format xlsx \
    --db ./devicelab.db

# 3) نفس المسار على محاكي عتاد حتمي (بدون جهاز حقيقي)
cargo run -p devicelab-cli -- run \
    --simulate worn-phone --mode standard --out ./reports

# 4) التحقق من بصمة التقرير وسلسلة الأدلة
cargo run -p devicelab-cli -- verify ./reports/<id>.json

# 5) لوحة التحكم المحلية (loopback فقط)
cargo run -p devicelab-cli -- serve \
    --db ./devicelab.db --reports ./reports
# http://127.0.0.1:7717

# 6) قياس الأداء (CPU / ذاكرة / تخزين اختياري)
cargo run -p devicelab-cli -- bench --quick
cargo run -p devicelab-cli -- bench --storage-dir /tmp/devicelab-bench

# 7) تدقيق الترجمة
cargo run -p devicelab-cli -- l10n check --min-percent 100

# 8) سرد عربي مدفوع بالأدلة، بلا نموذج
cargo run -p devicelab-cli -- ai compose ./reports/<id>.json \
    --locale ar --no-model --out ./reports/narrative.json

# 9) التحقق من مانيفست تحديث موقّع
cargo run -p devicelab-cli -- update trust
cargo run -p devicelab-cli -- update check ./manifest.json ./manifest.sig

# 10) التحقق من توقيع إضافة قبل تشغيلها (التحقق فقط؛ لا تنفيذ بعد)
cargo run -p devicelab-cli -- plugins verify manifest.json ./bin/plugin --key <hex-pubkey>
```

### محاكي العتاد

أربعة ملفات تعريف حتمية، موسومة بوضوح داخل التقرير:

- `healthy-laptop`
- `throttling-laptop`
- `worn-phone`
- `desktop` (بلا بطارية — تُظهر `NOT_AVAILABLE` ولا تُحتسب كنجاح)

## ما بُني في 0.2.0

| المجال | الحالة |
|---|---|
| تشخيص Linux | ترددات CPU لكل نواة، عدّادات EDAC، حرارة تحت حمل محدود، SMART اختياري، جرد CPU/RAM/تخزين/GPU/شبكة/صوت |
| التقارير | JSON، HTML (RTL + QR)، CSV، PDF (native + Chromium للنص المشكَّل)، XLSX بخمس أوراق |
| التحقق | بصمة canonical-JSON + سلسلة أدلة SHA-256، أمر `verify` مستقل |
| لوحة التحكم | SPA محلية: Dashboard / Reports / Diagnostic centre / Language / About، سمتان، RTL، 16 لغة |
| القياس | CPU أحادي/متعدد، ذاكرة، كتابة تخزين اختيارية، وسيط وانتشار، حراس معقولية |
| الترجمة | Fluent، 180 مفتاحاً؛ 16 لغة بتغطية 100%؛ EN/AR مراجَعة و14 مسودة بانتظار مراجعة ناطق أصلي |
| السرد الذكي | حزمة أدلة مغلقة + schema صارم + قائمة سماح للنسب + تحقق من حكم الإصلاح + fallback حتمي |
| التحديث | Ed25519 على البايتات قبل التحليل، قنوات، `minimum_from`، SHA-256 وطول، فشل مغلق بلا مفتاح |
| الإضافات | توقيع Ed25519 + إصدار API + hash نقطة الدخول؛ لا تنفيذ |

## البنية

```
apps/cli                         واجهة الأوامر + اختبارات end-to-end
crates/common                    الأنواع، رموز DL-E-*، JSON قانوني
crates/hardware-abstraction      HardwareProvider + نماذج العتاد + المحاكي
crates/diagnostic-core           تعريفات الاختبارات + 15 اختباراً مدمجاً
crates/orchestrator              الجدولة، المهلة، الإلغاء، حارس الحرارة
crates/benchmark-engine          CPU / ذاكرة / تخزين + حراس المعقولية
crates/scoring-engine            صحة × تغطية × ثقة، أوزان، حدود حرجة
crates/evidence-engine           سلسلة أدلة مرتبطة بـ SHA-256
crates/intelligence-engine       قواعد تشخيص حتمية + توصيات AR/EN
crates/reporting-engine          JSON / HTML / CSV / PDF / XLSX + fingerprint
crates/database                  SQLite: 15 جدولاً، ترحيل v1→v2، audit chain
crates/security                  منع Path Traversal، تنظيف الأسماء، إخفاء المعرفات
crates/plugin-api                توقيع Ed25519، توافق API، تحقق من hash
crates/i18n                      Fluent، 16 لغة، تغطية قابلة للقياس
crates/ai-engine                 حزمة أدلة + schema + fallback حتمي
crates/api-server                JSON API + SPA محلية (loopback)
crates/update-engine             تحقق التوقيع قبل التحليل، قنوات، قطع أثرية
adapters/linux                   procfs / sysfs / DMI مع اختبارات fixtures
```

## التحقق من التقرير

- `fingerprint` = SHA-256 لـ **canonical JSON** لمحتوى التقرير (بدون الحقل نفسه).
- كل دليل مُدرج في سلسلة: كل سجل يحمل hash السجل السابق.
- `devicelab verify` يعيد حساب البصمة والسلسلة وبيانات الأدلة، ويفشل إن تغيّر أي حقل.
- رمز QR في تقرير HTML يحمل `devicelab://verify/<id>?sha256=<fingerprint>`.
- البصمة **سلامة (integrity) وليست هوية (authenticity)**: من يعيد كتابة التقرير
  كاملاً يستطيع إعادة حسابها. توقيع الناشر غير منفّذ.

## البناء والاختبار

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --locked -p devicelab-cli --bin devicelab
```

المتطلبات: Rust مستقر (edition 2024، `rust-version = 1.89`)، و`gcc` لبناء SQLite
المضمّن (`rusqlite` بميزة `bundled`). أدوات اختيارية: Chromium لـ PDF العربي،
و`smartctl` لصحة التخزين.

قياسات 2026-12-07 على aarch64 Ubuntu 26.04 (PRoot): **215 اختباراً، 0 فشل**؛
البناء النصي `target/release/devicelab` بحجم 9,984,352 بايت، PIE، stripped،
يعتمد ديناميكياً على `libc/libm/libgcc_s`. هذه الأرقام محلية وليست وعداً بأن
البناء يعمل على منصتك.

## التوثيق

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — الطبقات واتجاه الاعتماديات.
- [docs/TEST-METHODOLOGY.md](docs/TEST-METHODOLOGY.md) — معايير كل اختبار.
- [docs/COMPATIBILITY.md](docs/COMPATIBILITY.md) — ما تم التحقق منه.
- [docs/STATUS.md](docs/STATUS.md) — مصفوفة المنفَّذ/غير المنفَّذ.
- [docs/KNOWN-LIMITATIONS.md](docs/KNOWN-LIMITATIONS.md) — القيود صراحة.
- [docs/platforms/PLATFORM_SUPPORT_MATRIX.md](docs/platforms/PLATFORM_SUPPORT_MATRIX.md) — المنصات.
- [docs/testing/TEST_STRATEGY.md](docs/testing/TEST_STRATEGY.md) — استراتيجية الاختبار.
- [docs/ui/UI_AUDIT.md](docs/ui/UI_AUDIT.md) — تدقيق الواجهة والتباين.
- [docs/ai/AI_ARCHITECTURE.md](docs/ai/AI_ARCHITECTURE.md) — ضوابط السرد.
- [docs/security/SECURITY_AUDIT.md](docs/security/SECURITY_AUDIT.md) — تدقيق أمني داخلي.
- [docs/UPDATE_SYSTEM.md](docs/UPDATE_SYSTEM.md) — نموذج التحديث والمفاتيح.
- [docs/PACKAGING_AND_DISTRIBUTION.md](docs/PACKAGING_AND_DISTRIBUTION.md) — ما يُبنى وما لا يُبنى.
- [CHANGELOG.md](CHANGELOG.md) — تاريخ التغييرات.
- [SECURITY.md](SECURITY.md) — الإبلاغ عن الثغرات.
- [CONTRIBUTING.md](CONTRIBUTING.md) — المساهمة.
- [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) — سلوك المجتمع.

## الترخيص

Apache-2.0 — انظر [LICENSE](LICENSE) و[NOTICE](NOTICE). الاسم والشعار محميان
وفق [TRADEMARKS.md](TRADEMARKS.md). © ZeidexSoft — https://zeidexsoft.com
