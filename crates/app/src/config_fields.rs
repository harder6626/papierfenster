//! Felder der Server-Konfiguration. Erzeugt aus der Weboberfläche von Paperless-ngx v3.6.3.

use crate::form::{Field, Input};
use crate::i18n::n;

/// (Abschnitt, Name der Umgebungsvariable, Feld)
pub const FIELDS: &[(&str, &str, Field)] = &[
    (
        n("OCR Settings"),
        "PAPERLESS_OCR_OUTPUT_TYPE",
        Field::new("output_type", n("Output Type"), Input::Options(&["pdf", "pdfa", "pdfa-1", "pdfa-2", "pdfa-3"])),
    ),
    (
        n("OCR Settings"),
        "PAPERLESS_OCR_LANGUAGE",
        Field::new("language", n("Language"), Input::Text),
    ),
    (
        n("OCR Settings"),
        "PAPERLESS_OCR_PAGES",
        Field::new("pages", n("Pages"), Input::Float),
    ),
    (
        n("OCR Settings"),
        "PAPERLESS_OCR_MODE",
        Field::new("mode", n("Mode"), Input::Options(&["auto", "force", "redo", "off"])),
    ),
    (
        n("OCR Settings"),
        "PAPERLESS_ARCHIVE_FILE_GENERATION",
        Field::new("archive_file_generation", n("Archive File Generation"), Input::Options(&["auto", "always", "never"])),
    ),
    (
        n("OCR Settings"),
        "PAPERLESS_OCR_IMAGE_DPI",
        Field::new("image_dpi", n("Image DPI"), Input::Float),
    ),
    (
        n("OCR Settings"),
        "PAPERLESS_OCR_CLEAN",
        Field::new("unpaper_clean", n("Clean"), Input::Options(&["clean", "clean-final", "none"])),
    ),
    (
        n("OCR Settings"),
        "PAPERLESS_OCR_DESKEW",
        Field::new("deskew", n("Deskew"), Input::Maybe),
    ),
    (
        n("OCR Settings"),
        "PAPERLESS_OCR_ROTATE_PAGES",
        Field::new("rotate_pages", n("Rotate Pages"), Input::Maybe),
    ),
    (
        n("OCR Settings"),
        "PAPERLESS_OCR_ROTATE_PAGES_THRESHOLD",
        Field::new("rotate_pages_threshold", n("Rotate Pages Threshold"), Input::Float),
    ),
    (
        n("OCR Settings"),
        "PAPERLESS_OCR_MAX_IMAGE_PIXELS",
        Field::new("max_image_pixels", n("Max Image Pixels"), Input::Float),
    ),
    (
        n("OCR Settings"),
        "PAPERLESS_OCR_COLOR_CONVERSION_STRATEGY",
        Field::new("color_conversion_strategy", n("Color Conversion Strategy"), Input::Options(&["LeaveColorUnchanged", "RGB", "UseDeviceIndependentColor", "Gray", "CMYK"])),
    ),
    (
        n("OCR Settings"),
        "PAPERLESS_OCR_USER_ARGS",
        Field::new("user_args", n("OCR Arguments"), Input::Json),
    ),
    (
        n("OCR Settings"),
        "PAPERLESS_REMOTE_OCR_ENGINE",
        Field::new("remote_ocr_engine", n("Remote OCR Engine"), Input::Options(&["azureai"])).hint(n("Enabling remote OCR sends documents to a third-party service for processing. Consider the privacy implications as well as potential costs before enabling.")),
    ),
    (
        n("OCR Settings"),
        "PAPERLESS_REMOTE_OCR_API_KEY",
        Field::new("remote_ocr_api_key", n("Remote OCR API Key"), Input::Secret),
    ),
    (
        n("OCR Settings"),
        "PAPERLESS_REMOTE_OCR_ENDPOINT",
        Field::new("remote_ocr_endpoint", n("Remote OCR Endpoint"), Input::Text).hint(n("Required when using the Azure AI engine.")),
    ),
    (
        n("OCR Settings"),
        "PAPERLESS_REMOTE_OCR_MODE",
        Field::new("remote_ocr_mode", n("Remote OCR Mode"), Input::Options(&["always", "workflow_only"])).hint(n("Which documents are sent to the remote engine. Use 'workflow_only' to keep remote OCR off unless a workflow enables it for a document.")),
    ),
    (
        n("General Settings"),
        "PAPERLESS_APP_LOGO",
        Field::new("app_logo", n("Application Logo"), Input::File),
    ),
    (
        n("General Settings"),
        "PAPERLESS_APP_TITLE",
        Field::new("app_title", n("Application Title"), Input::Text),
    ),
    (
        n("Barcode Settings"),
        "PAPERLESS_CONSUMER_ENABLE_BARCODES",
        Field::new("barcodes_enabled", n("Enable Barcodes"), Input::Maybe),
    ),
    (
        n("Barcode Settings"),
        "PAPERLESS_CONSUMER_BARCODE_TIFF_SUPPORT",
        Field::new("barcode_enable_tiff_support", n("Enable TIFF Support"), Input::Maybe),
    ),
    (
        n("Barcode Settings"),
        "PAPERLESS_CONSUMER_BARCODE_STRING",
        Field::new("barcode_string", n("Barcode String"), Input::Text),
    ),
    (
        n("Barcode Settings"),
        "PAPERLESS_CONSUMER_BARCODE_RETAIN_SPLIT_PAGES",
        Field::new("barcode_retain_split_pages", n("Retain Split Pages"), Input::Maybe),
    ),
    (
        n("Barcode Settings"),
        "PAPERLESS_CONSUMER_ENABLE_ASN_BARCODE",
        Field::new("barcode_enable_asn", n("Enable ASN"), Input::Maybe),
    ),
    (
        n("Barcode Settings"),
        "PAPERLESS_CONSUMER_ASN_BARCODE_PREFIX",
        Field::new("barcode_asn_prefix", n("ASN Prefix"), Input::Text),
    ),
    (
        n("Barcode Settings"),
        "PAPERLESS_CONSUMER_BARCODE_UPSCALE",
        Field::new("barcode_upscale", n("Upscale"), Input::Float),
    ),
    (
        n("Barcode Settings"),
        "PAPERLESS_CONSUMER_BARCODE_DPI",
        Field::new("barcode_dpi", n("DPI"), Input::Float),
    ),
    (
        n("Barcode Settings"),
        "PAPERLESS_CONSUMER_BARCODE_MAX_PAGES",
        Field::new("barcode_max_pages", n("Max Pages"), Input::Float),
    ),
    (
        n("Barcode Settings"),
        "PAPERLESS_CONSUMER_ENABLE_TAG_BARCODE",
        Field::new("barcode_enable_tag", n("Enable Tag Detection"), Input::Maybe),
    ),
    (
        n("Barcode Settings"),
        "PAPERLESS_CONSUMER_TAG_BARCODE_MAPPING",
        Field::new("barcode_tag_mapping", n("Tag Mapping"), Input::Json),
    ),
    (
        n("Barcode Settings"),
        "PAPERLESS_CONSUMER_TAG_BARCODE_SPLIT",
        Field::new("barcode_tag_split", n("Split on Tag Barcodes"), Input::Maybe),
    ),
    (
        n("Barcode Settings"),
        "PAPERLESS_CONSUMER_STORE_BARCODE_VALUES",
        Field::new("barcode_store_values", n("Store Barcode Contents"), Input::Maybe),
    ),
    (
        n("AI Settings"),
        "PAPERLESS_AI_ENABLED",
        Field::new("ai_enabled", n("AI Enabled"), Input::Maybe).hint(n("Consider privacy implications when enabling AI features, especially if using a remote model.")),
    ),
    (
        n("AI Settings"),
        "PAPERLESS_AI_LLM_EMBEDDING_BACKEND",
        Field::new("llm_embedding_backend", n("LLM Embedding Backend"), Input::Options(&["openai-like", "huggingface", "ollama"])),
    ),
    (
        n("AI Settings"),
        "PAPERLESS_AI_LLM_EMBEDDING_MODEL",
        Field::new("llm_embedding_model", n("LLM Embedding Model"), Input::Text),
    ),
    (
        n("AI Settings"),
        "PAPERLESS_AI_LLM_EMBEDDING_API_KEY",
        Field::new("llm_embedding_api_key", n("LLM Embedding API Key"), Input::Secret).hint(n("Used for embeddings when set, otherwise LLM API key is used.")),
    ),
    (
        n("AI Settings"),
        "PAPERLESS_AI_LLM_EMBEDDING_ENDPOINT",
        Field::new("llm_embedding_endpoint", n("LLM Embedding Endpoint"), Input::Text),
    ),
    (
        n("AI Settings"),
        "PAPERLESS_AI_LLM_EMBEDDING_CHUNK_SIZE",
        Field::new("llm_embedding_chunk_size", n("LLM Embedding Chunk Size"), Input::Float),
    ),
    (
        n("AI Settings"),
        "PAPERLESS_AI_LLM_CONTEXT_SIZE",
        Field::new("llm_context_size", n("LLM Context Size"), Input::Float),
    ),
    (
        n("AI Settings"),
        "PAPERLESS_AI_LLM_BACKEND",
        Field::new("llm_backend", n("LLM Backend"), Input::Options(&["openai-like", "ollama"])),
    ),
    (
        n("AI Settings"),
        "PAPERLESS_AI_LLM_MODEL",
        Field::new("llm_model", n("LLM Model"), Input::Text),
    ),
    (
        n("AI Settings"),
        "PAPERLESS_AI_LLM_API_KEY",
        Field::new("llm_api_key", n("LLM API Key"), Input::Secret),
    ),
    (
        n("AI Settings"),
        "PAPERLESS_AI_LLM_ENDPOINT",
        Field::new("llm_endpoint", n("LLM Endpoint"), Input::Text),
    ),
    (
        n("AI Settings"),
        "PAPERLESS_AI_LLM_OUTPUT_LANGUAGE",
        Field::new("llm_output_language", n("LLM Output Language"), Input::Text).hint(n("Language to use for generated AI suggestions. When unset, AI suggestions use the user's display language if explicitly set.")),
    ),
    (
        n("AI Settings"),
        "PAPERLESS_AI_LLM_REQUEST_TIMEOUT",
        Field::new("llm_request_timeout", n("LLM Request Timeout"), Input::Float).hint(n("Timeout in seconds for LLM requests.")),
    ),
];
