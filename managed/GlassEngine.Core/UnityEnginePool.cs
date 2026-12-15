namespace UnityEngine.Pool
{
    /// <summary>Interfaz de pool de Unity.</summary>
    public interface IObjectPool<T> where T : class
    {
        int CountInactive { get; }
        T Get();
        PooledObject<T> Get(out T v);
        void Release(T element);
        void Clear();
    }

    /// <summary>Objeto prestado de un pool de Unity.</summary>
    public struct PooledObject<T> : System.IDisposable where T : class
    {
        private readonly T? _toReturn;
        private readonly IObjectPool<T>? _pool;

        internal PooledObject(T value, IObjectPool<T> pool)
        {
            _toReturn = value;
            _pool = pool;
        }

        public void Dispose()
        {
            if (_toReturn != null)
                _pool?.Release(_toReturn);
        }
    }

    /// <summary>Pool de objetos de Unity con respaldo real.</summary>
    public class ObjectPool<T> : System.IDisposable, IObjectPool<T>
        where T : class
    {
        private readonly System.Collections.Generic.Stack<T> _stack =
            new System.Collections.Generic.Stack<T>();
        private readonly System.Func<T> _createFunc;
        private readonly System.Action<T>? _actionOnGet;
        private readonly System.Action<T>? _actionOnRelease;
        private readonly System.Action<T>? _actionOnDestroy;
        private readonly int _maxSize;
        private readonly bool _collectionCheck;

        public int CountAll { get; private set; }
        public int CountActive => CountAll - CountInactive;
        public int CountInactive => _stack.Count;

        public ObjectPool(
            System.Func<T> createFunc,
            System.Action<T>? actionOnGet = null,
            System.Action<T>? actionOnRelease = null,
            System.Action<T>? actionOnDestroy = null,
            bool collectionCheck = true,
            int defaultCapacity = 10,
            int maxSize = 10000)
        {
            _createFunc = createFunc;
            _actionOnGet = actionOnGet;
            _actionOnRelease = actionOnRelease;
            _actionOnDestroy = actionOnDestroy;
            _maxSize = maxSize;
            _collectionCheck = collectionCheck;
        }

        public T Get()
        {
            T element;
            if (_stack.Count == 0)
            {
                element = _createFunc();
                CountAll++;
            }
            else
            {
                element = _stack.Pop();
            }
            _actionOnGet?.Invoke(element);
            return element;
        }

        public PooledObject<T> Get(out T v)
        {
            v = Get();
            return new PooledObject<T>(v, this);
        }

        public void Release(T element)
        {
            if (_collectionCheck && _stack.Contains(element))
                throw new System.InvalidOperationException(
                    "El objeto ya fue liberado al pool.");
            _actionOnRelease?.Invoke(element);
            if (CountInactive < _maxSize)
                _stack.Push(element);
            else
                _actionOnDestroy?.Invoke(element);
        }

        public void Clear()
        {
            int activos = CountActive;
            if (_actionOnDestroy != null)
                foreach (var element in _stack)
                    _actionOnDestroy(element);
            _stack.Clear();
            CountAll = activos;
        }

        public void Dispose() => Clear();
    }

    /// <summary>Pool de listas de Unity.</summary>
    public static class ListPool<T>
    {
        private static readonly ObjectPool<System.Collections.Generic.List<T>>
            _pool = new ObjectPool<System.Collections.Generic.List<T>>(
                () => new System.Collections.Generic.List<T>(),
                null,
                list => list.Clear());

        public static System.Collections.Generic.List<T> Get() => _pool.Get();

        public static PooledObject<System.Collections.Generic.List<T>> Get(
            out System.Collections.Generic.List<T> value) =>
            _pool.Get(out value);

        public static void Release(
            System.Collections.Generic.List<T> toRelease) =>
            _pool.Release(toRelease);
    }
}
