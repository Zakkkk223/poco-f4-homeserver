#!/usr/bin/env bash
# ==============================================================================
# Voice-to-Text Helper untuk Hermes Agent (Groq Whisper / OpenAI Whisper API)
# Mendukung format: .ogg, .oga, .mp3, .m4a, .wav, .webm, .flac
#
# Konfigurasi kredensial di ~/.config/poco-voice.env (chmod 600):
#   GROQ_API_KEY="gsk_..."                  # Rekomendasi: gratis & super cepat
#   # Atau gunakan OpenAI:
#   # OPENAI_API_KEY="sk-..."
#   # Opsional override:
#   # WHISPER_API_URL="https://api.groq.com/openai/v1/audio/transcriptions"
#   # WHISPER_MODEL="whisper-large-v3-turbo"
#   # WHISPER_LANGUAGE="id"
#
# Penggunaan:
#   ./voice-transcribe.sh /path/ke/voice-note.ogg [kode_bahasa]
# ==============================================================================
set -euo pipefail

ENV_FILE="${POCO_VOICE_ENV:-${HOME}/.config/poco-voice.env}"
if [ -f "${ENV_FILE}" ]; then
    # shellcheck disable=SC1090
    source "${ENV_FILE}"
fi

usage() {
    echo "Penggunaan: $(basename "$0") <file-audio> [kode-bahasa, misal: id]" >&2
    exit 2
}

[ "$#" -ge 1 ] || usage

AUDIO_FILE="$1"
LANGUAGE="${2:-${WHISPER_LANGUAGE:-}}"

if [ ! -f "${AUDIO_FILE}" ] || [ ! -s "${AUDIO_FILE}" ]; then
    echo "Error: File audio tidak ditemukan atau kosong: ${AUDIO_FILE}" >&2
    exit 1
fi

case "${AUDIO_FILE,,}" in
    *.ogg|*.oga|*.mp3|*.m4a|*.wav|*.webm|*.flac|*.mp4)
        ;;
    *)
        echo "Peringatan: Ekstensi file tidak umum (${AUDIO_FILE}), tetap mencoba mengirim ke Whisper API..." >&2
        ;;
esac

if ! command -v curl >/dev/null 2>&1 || ! command -v jq >/dev/null 2>&1; then
    echo "Error: 'curl' dan 'jq' wajib terpasang (apt install -y curl jq)." >&2
    exit 1
fi

# Tentukan endpoint API, kunci, dan model secara otomatis
API_URL="${WHISPER_API_URL:-}"
API_KEY="${WHISPER_API_KEY:-}"
MODEL="${WHISPER_MODEL:-}"

if [ -n "${API_URL}" ]; then
    API_KEY="${API_KEY:-${GROQ_API_KEY:-${OPENAI_API_KEY:-}}}"
    MODEL="${MODEL:-whisper-large-v3-turbo}"
elif [ -n "${GROQ_API_KEY:-}" ]; then
    API_URL="https://api.groq.com/openai/v1/audio/transcriptions"
    API_KEY="${GROQ_API_KEY}"
    MODEL="${MODEL:-whisper-large-v3-turbo}"
elif [ -n "${OPENAI_API_KEY:-}" ]; then
    API_URL="https://api.openai.com/v1/audio/transcriptions"
    API_KEY="${OPENAI_API_KEY}"
    MODEL="${MODEL:-whisper-1}"
else
    echo "Error: GROQ_API_KEY atau OPENAI_API_KEY belum disetel di ${ENV_FILE}." >&2
    echo "Buat file ${ENV_FILE} berisi: GROQ_API_KEY=\"gsk_...\" lalu jalankan chmod 600 ${ENV_FILE}" >&2
    exit 1
fi

CURL_ARGS=(
    -sS
    -w "\n%{http_code}"
    -X POST "${API_URL}"
    -H "Authorization: Bearer ${API_KEY}"
    -F "file=@${AUDIO_FILE}"
    -F "model=${MODEL}"
    -F "response_format=json"
)

if [ -n "${LANGUAGE}" ]; then
    CURL_ARGS+=(-F "language=${LANGUAGE}")
fi

RAW_OUTPUT="$(curl "${CURL_ARGS[@]}")"
HTTP_CODE="${RAW_OUTPUT##*$'\n'}"
BODY="${RAW_OUTPUT%$'\n'*}"

if [ "${HTTP_CODE}" -lt 200 ] || [ "${HTTP_CODE}" -ge 300 ]; then
    ERR_MSG="$(printf '%s' "${BODY}" | jq -r '.error.message // .error // empty' 2>/dev/null || true)"
    echo "Error: Whisper API mengembalikan HTTP ${HTTP_CODE}${ERR_MSG:+: ${ERR_MSG}}" >&2
    exit 1
fi

TEXT="$(printf '%s' "${BODY}" | jq -r '.text // empty' 2>/dev/null | sed -e 's/^[[:space:]]*//' -e 's/[[:space:]]*$//')"
if [ -z "${TEXT}" ]; then
    echo "Error: Tidak ada teks transkripsi yang diterima dari API." >&2
    exit 1
fi

printf '%s\n' "${TEXT}"
