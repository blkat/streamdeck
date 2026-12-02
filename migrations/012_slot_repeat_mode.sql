-- Comportement d'une touche Son quand on rappuie pendant la lecture :
-- NULL = réglage général, 'restart' = recommence, 'overlap' = superpose, 'toggle' = arrête.
ALTER TABLE slots ADD COLUMN repeat_mode TEXT;
