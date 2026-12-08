namespace UnityEngine
{
    /// <summary>
    /// Espejo del struct Resolution de Unity. El uso del corpus es width/height
    /// y refreshRate se incluye por paridad con el struct original.
    /// </summary>
    public struct Resolution
    {
        public int width;
        public int height;
        public int refreshRate;

        public Resolution(int width, int height, int refreshRate)
        {
            this.width = width;
            this.height = height;
            this.refreshRate = refreshRate;
        }

        public override string ToString()
        {
            return $"{width} x {height} @ {refreshRate}Hz";
        }
    }

    /// <summary>
    /// Fachada estática de la pantalla. En esta v1 no existe puente nativo de
    /// ventana, por lo que SetResolution aún no redimensiona la ventana real del
    /// motor. El respaldo local (1920x1080, 60 Hz, no pantalla completa) es la
    /// fuente de verdad de la fachada hasta que exista ese puente.
    /// </summary>
    public static class Screen
    {
        private static int _width = 1920;
        private static int _height = 1080;
        private static int _refreshRate = 60;
        private static bool _fullScreen = false;

        public static int width
        {
            get { return _width; }
        }

        public static int height
        {
            get { return _height; }
        }

        public static bool fullScreen
        {
            get { return _fullScreen; }
            set { _fullScreen = value; }
        }

        public static Resolution currentResolution
        {
            get { return new Resolution(_width, _height, _refreshRate); }
        }

        public static Resolution[] resolutions
        {
            get { return new Resolution[] { currentResolution }; }
        }

        public static void SetResolution(int width, int height, bool fullscreen)
        {
            _width = width;
            _height = height;
            _fullScreen = fullscreen;
        }
    }
}
