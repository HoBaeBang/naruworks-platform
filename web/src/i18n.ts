import i18n from 'i18next';
import { initReactI18next } from 'react-i18next';

const defaultLanguage = navigator.language.toLowerCase().startsWith('en') ? 'en' : 'ko';

void i18n.use(initReactI18next).init({
  lng: defaultLanguage,
  fallbackLng: 'ko',
  interpolation: { escapeValue: false },
  resources: {
    ko: {
      translation: {
        brand: 'NaruWorks',
        tagline: 'Google 계정 하나로 오픈소스 서비스를 바로 쓰고, 결과물을 나루 드라이브에 모으는 플랫폼',
        statusReady: 'Slice 0 기반 준비 완료 — 디자인 톤 확정 대기',
        footerOperator: 'Dev. Aslan0',
        switchLanguage: 'English',
      },
    },
    en: {
      translation: {
        brand: 'NaruWorks',
        tagline: 'Sign in with Google to use open-source apps and save everything to Naru Drive.',
        statusReady: 'Slice 0 foundation ready — awaiting design tone selection',
        footerOperator: 'Dev. Aslan0',
        switchLanguage: '한국어',
      },
    },
  },
});

export default i18n;
