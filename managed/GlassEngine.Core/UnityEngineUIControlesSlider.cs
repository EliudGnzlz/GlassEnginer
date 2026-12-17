using UnityEngine.Events;

namespace UnityEngine.UI
{
    /// <summary>
    /// Slider de Unity en su namespace real (respaldo local
    /// declarado; el de UnityEngine queda como respaldo viejo).
    /// </summary>
    public class Slider : Selectable
    {
        public enum Direction
        {
            LeftToRight = 0,
            RightToLeft = 1,
            BottomToTop = 2,
            TopToBottom = 3,
        }

        public class SliderEvent : UnityEvent<float> { }

        private float _value;
        private float _minValue;
        private float _maxValue = 1f;

        public RectTransform? fillRect { get; set; }
        public RectTransform? handleRect { get; set; }
        public Direction direction { get; set; } = Direction.LeftToRight;
        public bool wholeNumbers { get; set; }
        /// <summary>Legacy serializado de Unity (m_Size): se conserva.</summary>
        public float size { get; set; }
        /// <summary>Legacy serializado de Unity (m_NumberOfSteps).</summary>
        public int numberOfSteps { get; set; }
        public SliderEvent onValueChanged { get; } = new SliderEvent();

        public float minValue
        {
            get => _minValue;
            set { _minValue = value; Set(_value); }
        }

        public float maxValue
        {
            get => _maxValue;
            set { _maxValue = value; Set(_value); }
        }

        public float value
        {
            get => _value;
            set => Set(value);
        }

        public float normalizedValue
        {
            get => _maxValue > _minValue
                ? (_value - _minValue) / (_maxValue - _minValue)
                : 0f;
            set => Set(_minValue + value * (_maxValue - _minValue));
        }

        public void SetValueWithoutNotify(float input) =>
            _value = Clamp(input);

        private float Clamp(float input)
        {
            float v = input < _minValue ? _minValue
                : input > _maxValue ? _maxValue : input;
            return wholeNumbers ? UnityEngine.Mathf.Round(v) : v;
        }

        private void Set(float input)
        {
            float nuevo = Clamp(input);
            if (nuevo == _value)
                return;
            _value = nuevo;
            onValueChanged.Invoke(_value);
        }
    }

    /// <summary>Toggle de Unity en su namespace real.</summary>
    public class Toggle : Selectable
    {
        public enum ToggleTransition
        {
            None = 0,
            Fade = 1,
        }

        public class ToggleEvent : UnityEvent<bool> { }

        public ToggleTransition toggleTransition { get; set; } =
            ToggleTransition.Fade;

        private bool _isOn;

        public Graphic? graphic { get; set; }
        public ToggleGroup? group { get; set; }
        public ToggleEvent onValueChanged { get; } = new ToggleEvent();

        public bool isOn
        {
            get => _isOn;
            set
            {
                if (_isOn == value)
                    return;
                _isOn = value;
                onValueChanged.Invoke(_isOn);
            }
        }

        public void SetIsOnWithoutNotify(bool value) => _isOn = value;
    }

    /// <summary>Grupo de toggles de Unity.</summary>
    public class ToggleGroup : EventSystems.UIBehaviour
    {
        public bool allowSwitchOff { get; set; }
    }

    /// <summary>Scrollbar de Unity en su namespace real.</summary>
    public class Scrollbar : Selectable
    {
        public enum Direction
        {
            LeftToRight = 0,
            RightToLeft = 1,
            BottomToTop = 2,
            TopToBottom = 3,
        }

        public class ScrollEvent : UnityEvent<float> { }

        private float _value;

        public RectTransform? handleRect { get; set; }
        public Direction direction { get; set; } = Direction.LeftToRight;
        public float size { get; set; } = 0.2f;
        public int numberOfSteps { get; set; }
        public ScrollEvent onValueChanged { get; } = new ScrollEvent();

        public float value
        {
            get => _value;
            set
            {
                float nuevo = value < 0f ? 0f : value > 1f ? 1f : value;
                if (nuevo == _value)
                    return;
                _value = nuevo;
                onValueChanged.Invoke(_value);
            }
        }

        public void SetValueWithoutNotify(float input) =>
            _value = input < 0f ? 0f : input > 1f ? 1f : input;
    }

    /// <summary>Dropdown de Unity en su namespace real.</summary>
    public class Dropdown : Selectable
    {
        public class DropdownEvent : UnityEvent<int> { }

        public class OptionData
        {
            public string text { get; set; } = "";
            public Sprite? image { get; set; }

            public OptionData() { }

            public OptionData(string text)
            {
                this.text = text;
            }

            public OptionData(Sprite image)
            {
                this.image = image;
            }

            public OptionData(string text, Sprite image)
            {
                this.text = text;
                this.image = image;
            }
        }

        private int _value;

        public System.Collections.Generic.List<OptionData> options { get; } =
            new System.Collections.Generic.List<OptionData>();
        public Text? captionText { get; set; }
        public Image? captionImage { get; set; }
        public DropdownEvent onValueChanged { get; } = new DropdownEvent();

        public int value
        {
            get => _value;
            set
            {
                if (_value == value)
                    return;
                _value = value;
                onValueChanged.Invoke(_value);
            }
        }

        public void SetValueWithoutNotify(int input) => _value = input;

        public void AddOptions(
            System.Collections.Generic.List<OptionData> options) =>
            this.options.AddRange(options);

        public void AddOptions(
            System.Collections.Generic.List<string> options)
        {
            foreach (string texto in options)
                this.options.Add(new OptionData(texto));
        }

        public void ClearOptions() => options.Clear();

        public void RefreshShownValue() { }
    }
}
