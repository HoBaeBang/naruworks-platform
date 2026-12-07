import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';

type ThemeMode = 'light' | 'dark';

export function App() {
  const { t, i18n } = useTranslation();
  const [theme, setTheme] = useState<ThemeMode>('light');

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);

  const toggleLanguage = () => {
    void i18n.changeLanguage(i18n.language === 'ko' ? 'en' : 'ko');
  };

  const toggleTheme = () => {
    setTheme((prev) => (prev === 'light' ? 'dark' : 'light'));
  };

  return (
    <div className="min-h-screen flex flex-col">
      <header
        className="h-14 border-b px-6 flex items-center justify-between"
        style={{ borderColor: 'var(--naru-border)', backgroundColor: 'var(--naru-surface)' }}
      >
        <span className="font-semibold tracking-tight text-base">{t('brand')}</span>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={toggleLanguage}
            className="px-3 py-1.5 text-sm rounded-md border cursor-pointer"
            style={{ borderColor: 'var(--naru-border)' }}
          >
            {t('switchLanguage')}
          </button>
          <button
            type="button"
            onClick={toggleTheme}
            className="px-3 py-1.5 text-sm rounded-md border cursor-pointer"
            style={{ borderColor: 'var(--naru-border)' }}
          >
            {theme === 'light' ? 'Dark' : 'Light'}
          </button>
        </div>
      </header>

      <main className="flex-1 flex flex-col items-center justify-center px-6 text-center gap-3">
        <h1 className="text-2xl font-bold">{t('brand')}</h1>
        <p className="max-w-lg text-sm" style={{ color: 'var(--naru-text-muted)' }}>
          {t('tagline')}
        </p>
        <div
          className="mt-2 px-4 py-2 rounded-lg text-xs font-medium border"
          style={{
            borderColor: 'var(--naru-border)',
            backgroundColor: 'var(--naru-surface)',
          }}
        >
          {t('statusReady')}
        </div>
      </main>

      <footer
        className="border-t py-4 px-6 text-xs flex items-center justify-center gap-4"
        style={{ borderColor: 'var(--naru-border)', color: 'var(--naru-text-muted)' }}
      >
        <span>aslanhobae@gmail.com</span>
        <span>·</span>
        <span>{t('footerOperator')}</span>
      </footer>
    </div>
  );
}
