import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import '../base.css';
import '../shared/shared.css';
import './lab.css';
import { Lab } from './Lab.tsx';

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <Lab />
  </StrictMode>,
);
