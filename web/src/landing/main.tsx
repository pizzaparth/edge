import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import '../base.css';
import '../shared/shared.css';
import './landing.css';
import { Landing } from './Landing.tsx';

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <Landing />
  </StrictMode>,
);
